/* What sites may do and what is kept from them: pop-ups and autoplay by host, web notifications, the content
 * filter that blocks trackers (compiled by WebKit from the rules lara wrote), fetching the block lists, and
 * removing one site's data. */
#include <string.h>

#include "lara-web.h"

#define FILTER_NAME "lara"
/* The most a block list may be. */
#define LIST_MAX (16 * 1024 * 1024)

struct policy {
    gboolean popups, autoplay;
    int notifications; /* enum notify */
};
enum notify { NOTIFY_ASK, NOTIFY_ALLOWED, NOTIFY_BLOCKED };

static GHashTable *policies; /* host -> struct policy */
static struct policy usual;
static WebKitUserContentManager *content;
static WebKitNetworkSession *session;
static WebKitUserContentFilterStore *store;
static SoupSession *http;

/* The origins of the hosts with a choice. The choices are kept by host, so only the usual ports are named. */
static void on_initialize_notifications(WebKitWebContext *context)
{
    GList *allowed = NULL, *refused = NULL;
    GHashTableIter iter;
    const char *host;
    struct policy *policy;
    g_hash_table_iter_init(&iter, policies);
    while (g_hash_table_iter_next(&iter, (gpointer *)&host, (gpointer *)&policy)) {
        if (policy->notifications == NOTIFY_ASK) continue;
        GList **list = policy->notifications == NOTIFY_ALLOWED ? &allowed : &refused;
        *list = g_list_prepend(*list, webkit_security_origin_new("https", host, 0));
        *list = g_list_prepend(*list, webkit_security_origin_new("http", host, 0));
    }
    webkit_web_context_initialize_notification_permissions(context, allowed, refused);
    g_list_free_full(allowed, (GDestroyNotify)webkit_security_origin_unref);
    g_list_free_full(refused, (GDestroyNotify)webkit_security_origin_unref);
}

void lara_sites_init(WebKitNetworkSession *network, WebKitUserContentManager *of, const char *cache_dir)
{
    session = network;
    content = of;
    policies = g_hash_table_new_full(g_str_hash, g_str_equal, g_free, g_free);
    g_autofree char *folder = g_build_filename(cache_dir, "filters", NULL);
    store = webkit_user_content_filter_store_new(folder);
    /* Each new web process starts with what was chosen, so that Notification.permission says so. */
    g_signal_connect(webkit_web_context_get_default(), "initialize-notification-permissions",
                     G_CALLBACK(on_initialize_notifications), NULL);
}

/* ---- pop-ups and autoplay ---- */

/* Lines "host TAB popups TAB autoplay TAB notifications" (protocol.h); the host "*" is for all others. */
void lara_sites_policy(const char *text)
{
    g_hash_table_remove_all(policies);
    usual = (struct policy){ FALSE, FALSE, NOTIFY_ASK };
    g_auto(GStrv) lines = g_strsplit(text, "\n", -1);
    for (char **line = lines; *line; line++) {
        g_auto(GStrv) fields = g_strsplit(*line, "\t", 4);
        if (g_strv_length(fields) != 4) continue;
        int notifications = fields[3][0] == '1' ? NOTIFY_ALLOWED
                            : fields[3][0] == '2' ? NOTIFY_BLOCKED : NOTIFY_ASK;
        struct policy policy = { fields[1][0] == '1', fields[2][0] == '1', notifications };
        if (!strcmp(fields[0], "*")) usual = policy;
        else g_hash_table_insert(policies, g_strdup(fields[0]), g_memdup2(&policy, sizeof policy));
    }
}

static struct policy policy_of(const char *uri)
{
    g_autoptr(GUri) parsed = uri ? g_uri_parse(uri, G_URI_FLAGS_NONE, NULL) : NULL;
    const char *host = parsed ? g_uri_get_host(parsed) : NULL;
    struct policy *chosen = host ? g_hash_table_lookup(policies, host) : NULL;
    return chosen ? *chosen : usual;
}

gboolean lara_sites_popups(const char *uri) { return policy_of(uri).popups; }

/* Lets the page a navigation leads to start sound by itself when its host may; else only silent video starts. */
void lara_sites_navigate(WebKitPolicyDecision *decision, const char *uri)
{
    g_autoptr(WebKitWebsitePolicies) rules = webkit_website_policies_new_with_policies(
        "autoplay", policy_of(uri).autoplay ? WEBKIT_AUTOPLAY_ALLOW : WEBKIT_AUTOPLAY_ALLOW_WITHOUT_SOUND, NULL);
    webkit_policy_decision_use_with_policies(decision, rules);
}

/* ---- notifications ---- */

/* navigator.permissions.query(): only notifications have a state of their own. */
static gboolean on_query(WebKitWebView *web, WebKitPermissionStateQuery *query, gpointer data)
{
    (void)data;
    if (strcmp(webkit_permission_state_query_get_name(query), "notifications")) return FALSE;
    WebKitSecurityOrigin *origin = webkit_permission_state_query_get_security_origin(query);
    const char *host = webkit_security_origin_get_host(origin);
    struct policy *chosen = host ? g_hash_table_lookup(policies, host) : NULL;
    int notifications = webkit_web_view_get_network_session(web) != session ? NOTIFY_BLOCKED
                        : chosen ? chosen->notifications : usual.notifications;
    webkit_permission_state_query_finish(query, notifications == NOTIFY_ALLOWED ? WEBKIT_PERMISSION_STATE_GRANTED
                                                : notifications == NOTIFY_BLOCKED ? WEBKIT_PERMISSION_STATE_DENIED
                                                                                  : WEBKIT_PERMISSION_STATE_PROMPT);
    return TRUE;
}

static gboolean on_notification(WebKitWebView *web, WebKitNotification *notification, gpointer id)
{
    (void)web;
    const char *title = webkit_notification_get_title(notification);
    const char *body = webkit_notification_get_body(notification);
    g_autofree char *line = g_strdup(title ? title : "");
    for (char *c = line; *c; c++)
        if (*c == '\n') *c = ' ';
    g_autofree char *text = g_strdup_printf("%.200s\n%.400s", line, body ? body : "");
    g_autofree char *valid = g_utf8_make_valid(text, -1);
    lara_send(LARA_NOTIFICATION, GPOINTER_TO_UINT(id), 0, 0, 0, 0, valid, -1);
    return TRUE; /* lara posts it */
}

void lara_sites_attach(WebKitWebView *web, uint32_t id)
{
    g_signal_connect(web, "show-notification", G_CALLBACK(on_notification), GUINT_TO_POINTER(id));
    g_signal_connect(web, "query-permission-state", G_CALLBACK(on_query), NULL);
}

/* ---- the content filter ---- */

/* Blocking is on: a filter that was still being compiled or loaded when it was turned off is not added. */
static gboolean filtering;

static void add_filter(WebKitUserContentFilter *filter)
{
    if (!filtering) {
        webkit_user_content_filter_unref(filter);
        return;
    }
    webkit_user_content_manager_remove_all_filters(content);
    webkit_user_content_manager_add_filter(content, filter);
    webkit_user_content_filter_unref(filter);
    lara_send(LARA_FILTERED, 0, 1, 0, 0, 0, NULL, -1);
}

static void on_compiled(GObject *source, GAsyncResult *result, gpointer data)
{
    (void)data;
    g_autoptr(GError) error = NULL;
    WebKitUserContentFilter *filter =
        webkit_user_content_filter_store_save_finish(WEBKIT_USER_CONTENT_FILTER_STORE(source), result, &error);
    if (filter) add_filter(filter);
    else {
        g_printerr("lara-web: block rules: %s\n", error->message);
        lara_send(LARA_FILTERED, 0, 0, 0, 0, 0, NULL, -1);
    }
}

static char *rules_path;

static void compile_rules(void)
{
    char *data = NULL;
    gsize size = 0;
    if (!rules_path || !g_file_get_contents(rules_path, &data, &size, NULL)) {
        lara_send(LARA_FILTERED, 0, 0, 0, 0, 0, NULL, -1);
        return;
    }
    g_autoptr(GBytes) rules = g_bytes_new_take(data, size);
    webkit_user_content_filter_store_save(store, FILTER_NAME, rules, NULL, on_compiled, NULL);
}

static void on_loaded(GObject *source, GAsyncResult *result, gpointer data)
{
    (void)data;
    WebKitUserContentFilter *filter =
        webkit_user_content_filter_store_load_finish(WEBKIT_USER_CONTENT_FILTER_STORE(source), result, NULL);
    if (filter) add_filter(filter);
    else compile_rules(); /* not compiled yet, or by another version of WebKit */
}

/* Blocking on (changed: the rules in `path` are new and must be compiled again) or off. */
void lara_sites_filter(gboolean on, gboolean changed, const char *path)
{
    filtering = on;
    if (!on) {
        webkit_user_content_manager_remove_all_filters(content);
        return;
    }
    g_free(rules_path);
    rules_path = g_strdup(path);
    if (changed) compile_rules();
    else webkit_user_content_filter_store_load(store, FILTER_NAME, NULL, on_loaded, NULL);
}

/* ---- the lists ---- */

struct fetch {
    int serial;
    char *path;
    SoupMessage *message;
};

static void on_fetched(GObject *source, GAsyncResult *result, gpointer data)
{
    struct fetch *fetch = data;
    g_autoptr(GBytes) body = soup_session_send_and_read_finish(SOUP_SESSION(source), result, NULL);
    gboolean written = FALSE;
    if (body && soup_message_get_status(fetch->message) == SOUP_STATUS_OK && g_bytes_get_size(body) <= LIST_MAX) {
        gsize size;
        const char *bytes = g_bytes_get_data(body, &size);
        /* A list says what it is on its first line: a sign-in page of a hotel's network must not replace it. */
        written = size > 8 && !memcmp(bytes, "[Adblock", 8) && g_file_set_contents(fetch->path, bytes, (gssize)size, NULL);
    }
    lara_send(LARA_FETCHED, 0, fetch->serial, written, 0, 0, NULL, -1);
    g_object_unref(fetch->message);
    g_free(fetch->path);
    g_free(fetch);
}

/* Text: an https address, newline, the file to write it to. */
void lara_sites_fetch(int serial, const char *text)
{
    g_auto(GStrv) parts = g_strsplit(text, "\n", 2);
    SoupMessage *message = g_strv_length(parts) == 2 && g_str_has_prefix(parts[0], "https://")
                               ? soup_message_new("GET", parts[0]) : NULL;
    if (!message) {
        lara_send(LARA_FETCHED, 0, serial, 0, 0, 0, NULL, -1);
        return;
    }
    if (!http) http = soup_session_new_with_options("timeout", 30, "user-agent", "Lara/1.0", NULL);
    struct fetch *fetch = g_new(struct fetch, 1);
    *fetch = (struct fetch){ serial, g_strdup(parts[1]), message };
    soup_session_send_and_read_async(http, message, G_PRIORITY_LOW, NULL, on_fetched, fetch);
}

/* ---- one site's data ---- */

static void on_data(GObject *source, GAsyncResult *result, gpointer data)
{
    g_autofree char *host = data;
    WebKitWebsiteDataManager *manager = WEBKIT_WEBSITE_DATA_MANAGER(source);
    GList *all = webkit_website_data_manager_fetch_finish(manager, result, NULL), *of_host = NULL;
    for (GList *item = all; item; item = item->next) {
        /* data is kept by domain: the host, or a domain it is under */
        const char *name = webkit_website_data_get_name(item->data);
        size_t n = strlen(name), h = strlen(host);
        if (!strcmp(host, name) || (h > n && !strcmp(host + h - n, name) && host[h - n - 1] == '.'))
            of_host = g_list_prepend(of_host, item->data);
    }
    if (of_host)
        webkit_website_data_manager_remove(manager, WEBKIT_WEBSITE_DATA_ALL, of_host, NULL, NULL, NULL);
    g_list_free(of_host);
    g_list_free_full(all, (GDestroyNotify)webkit_website_data_unref);
}

void lara_sites_clear(const char *host)
{
    webkit_website_data_manager_fetch(webkit_network_session_get_website_data_manager(session),
                                      WEBKIT_WEBSITE_DATA_ALL, NULL, on_data, g_strdup(host));
}
