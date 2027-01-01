/* What a page or a server asks and waits for: alert, confirm, prompt, the question before a page is left, drop-down
 * lists, the password of a server and files to upload. lara draws the question and answers (LARA_ASK, LARA_ANSWER).
 * A view has one question at a time; one that is dropped is refused, so that no page waits forever.
 * Also here: tooltips, search suggestions and clearing the session's data. */
#include <stdio.h>
#include <string.h>

#include "lara-web.h"

/* The longest text of a question, message or list that is passed on. */
#define TEXT_LIMIT 8192
#define ROWS_LIMIT 500
/* The script world of the tooltip script: pages cannot see it or send its messages. */
#define WORLD "lara"

struct ask {
    uint32_t view;
    int request, kind;
    gpointer object; /* the dialog, menu or request; NULL once answered */
};

static WebKitNetworkSession *session;
static int last_request;
static uint32_t pointed; /* the view the pointer was last over */

static void ask_free(gpointer data)
{
    struct ask *ask = data;
    if (ask->object) {
        switch (ask->kind) {
        case LARA_ASK_SELECT:
            g_signal_handlers_disconnect_by_data(ask->object, ask);
            webkit_option_menu_close(ask->object);
            g_object_unref(ask->object);
            break;
        case LARA_ASK_AUTH:
            webkit_authentication_request_cancel(ask->object);
            g_object_unref(ask->object);
            break;
        case LARA_ASK_NOTIFY:
            webkit_permission_request_deny(ask->object);
            g_object_unref(ask->object);
            break;
        case LARA_ASK_FILE:
            webkit_file_chooser_request_cancel(ask->object);
            g_object_unref(ask->object);
            break;
        default:
            webkit_script_dialog_close(ask->object); /* without an answer: confirm and prompt say no */
            webkit_script_dialog_unref(ask->object);
            break;
        }
    }
    g_free(ask);
}

static struct ask *ask_of(WebKitWebView *web) { return g_object_get_data(G_OBJECT(web), "lara-ask"); }

static struct ask *ask_new(WebKitWebView *web, uint32_t view, int kind, gpointer object)
{
    struct ask *ask = g_new0(struct ask, 1);
    ask->view = view;
    ask->kind = kind;
    ask->request = ++last_request;
    ask->object = object;
    g_object_set_data_full(G_OBJECT(web), "lara-ask", ask, ask_free); /* refuses the one before */
    return ask;
}

static void ask_drop(WebKitWebView *web)
{
    struct ask *ask = ask_of(web);
    if (!ask) return;
    lara_send(LARA_ASK_GONE, ask->view, ask->request, 0, 0, 0, NULL, -1);
    g_object_set_data(G_OBJECT(web), "lara-ask", NULL);
}

/* ---- script dialogs ---- */

static uint32_t id_of(WebKitWebView *web) { return GPOINTER_TO_UINT(g_object_get_data(G_OBJECT(web), "lara-id")); }

static gboolean on_dialog(WebKitWebView *web, WebKitScriptDialog *dialog)
{
    WebKitScriptDialogType type = webkit_script_dialog_get_dialog_type(dialog);
    int kind = type == WEBKIT_SCRIPT_DIALOG_ALERT ? LARA_ASK_ALERT
             : type == WEBKIT_SCRIPT_DIALOG_CONFIRM ? LARA_ASK_CONFIRM
             : type == WEBKIT_SCRIPT_DIALOG_PROMPT ? LARA_ASK_PROMPT : LARA_ASK_LEAVE;
    const char *message = webkit_script_dialog_get_message(dialog);
    const char *preset = kind == LARA_ASK_PROMPT ? webkit_script_dialog_prompt_get_default_text(dialog) : NULL;
    g_autofree char *shown = g_utf8_make_valid(message ? message : "", -1);
    if (strlen(shown) > TEXT_LIMIT) *g_utf8_find_prev_char(shown, shown + TEXT_LIMIT) = '\0';
    g_autofree char *text = g_strconcat(shown, preset, NULL);
    struct ask *ask = ask_new(web, id_of(web), kind, webkit_script_dialog_ref(dialog));
    lara_send(LARA_ASK, ask->view, kind, ask->request, (int)strlen(shown), 0, text, -1);
    return TRUE;
}

/* ---- drop-down lists ---- */

static void on_menu_closed(WebKitOptionMenu *menu, struct ask *ask)
{
    (void)menu;
    WebKitWebView *web = g_object_get_data(G_OBJECT(menu), "lara-web");
    if (web && ask_of(web) == ask) ask_drop(web);
}

static gboolean on_option_menu(WebKitWebView *web, WebKitOptionMenu *menu, WebKitRectangle *area)
{
    guint rows = MIN(webkit_option_menu_get_n_items(menu), ROWS_LIMIT);
    g_autoptr(GString) text = g_string_new(NULL);
    g_string_printf(text, "%d %d %d %d\n", area->x, area->y, area->width, area->height);
    for (guint i = 0; i < rows && text->len < LARA_TEXT_MAX - 512; i++) {
        WebKitOptionMenuItem *item = webkit_option_menu_get_item(menu, i);
        const char *label = webkit_option_menu_item_get_label(item);
        char mark = webkit_option_menu_item_is_group_label(item) ? '#'
                  : !webkit_option_menu_item_is_enabled(item) ? '-'
                  : webkit_option_menu_item_is_selected(item) ? '*' : ' ';
        g_string_append_c(text, mark);
        for (int n = 0; label && *label && n < 200; label++, n++)
            g_string_append_c(text, *label == '\n' ? ' ' : *label);
        g_string_append_c(text, '\n');
    }
    struct ask *ask = ask_new(web, id_of(web), LARA_ASK_SELECT, g_object_ref(menu));
    g_object_set_data(G_OBJECT(menu), "lara-web", web);
    g_signal_connect(menu, "close", G_CALLBACK(on_menu_closed), ask);
    lara_send(LARA_ASK, ask->view, LARA_ASK_SELECT, ask->request, (int)rows, 0, text->str, -1);
    return TRUE;
}

/* ---- passwords and files ---- */

static gboolean on_authenticate(WebKitWebView *web, WebKitAuthenticationRequest *request)
{
    struct ask *ask = ask_new(web, id_of(web), LARA_ASK_AUTH, g_object_ref(request));
    const char *host = webkit_authentication_request_get_host(request);
    const char *realm = webkit_authentication_request_get_realm(request);
    g_autofree char *text = g_strdup_printf("%s\n%.200s", host ? host : "", realm ? realm : "");
    lara_send(LARA_ASK, ask->view, LARA_ASK_AUTH, ask->request,
              webkit_authentication_request_is_retry(request), 0, text, -1);
    return TRUE;
}

/* The endings ("pdf,png") the page's accept list names; MIME types become the endings GLib knows for them. */
static gboolean on_file_chooser(WebKitWebView *web, WebKitFileChooserRequest *request)
{
    const gchar *const *types = webkit_file_chooser_request_get_mime_types(request);
    g_autoptr(GString) endings = g_string_new(NULL);
    for (int i = 0; types && types[i]; i++) {
        const char *ending = types[i][0] == '.' ? types[i] + 1 : strchr(types[i], '/');
        if (!ending) continue;
        if (types[i][0] != '.') ending++;
        /* Image wildcards and types whose name is no ending ("vnd.ms-excel") ask for every file */
        if (!*ending || strspn(ending, "abcdefghijklmnopqrstuvwxyz0123456789") != strlen(ending)) {
            g_string_truncate(endings, 0);
            break;
        }
        g_string_append_printf(endings, "%s%s", endings->len ? "," : "", ending);
    }
    struct ask *ask = ask_new(web, id_of(web), LARA_ASK_FILE, g_object_ref(request));
    lara_send(LARA_ASK, ask->view, LARA_ASK_FILE, ask->request, 0, 0, endings->str, -1);
    return TRUE;
}

/* ---- permissions ---- */

/* Only notifications can be asked about: camera, microphone, location and the rest are refused. */
static gboolean on_permission(WebKitWebView *web, WebKitPermissionRequest *request)
{
    if (!WEBKIT_IS_NOTIFICATION_PERMISSION_REQUEST(request)) {
        webkit_permission_request_deny(request);
        return TRUE;
    }
    struct ask *ask = ask_new(web, id_of(web), LARA_ASK_NOTIFY, g_object_ref(request));
    lara_send(LARA_ASK, ask->view, LARA_ASK_NOTIFY, ask->request, 0, 0, NULL, -1);
    return TRUE;
}

/* ---- the answer ---- */

void lara_ask_answer(WebKitWebView *web, const struct lara_header *header, const char *text)
{
    struct ask *ask = ask_of(web);
    if (!ask || !ask->object || ask->request != header->value[0]) return;
    gboolean accepted = header->value[1] != 0;
    switch (ask->kind) {
    case LARA_ASK_CONFIRM:
    case LARA_ASK_LEAVE:
        webkit_script_dialog_confirm_set_confirmed(ask->object, accepted);
        break;
    case LARA_ASK_PROMPT:
        if (accepted) webkit_script_dialog_prompt_set_text(ask->object, text);
        break;
    case LARA_ASK_SELECT: {
        int row = header->value[2];
        /* Choosing closes the list, which must not free it under our feet. */
        g_signal_handlers_disconnect_by_data(ask->object, ask);
        if (accepted && row >= 0 && (guint)row < webkit_option_menu_get_n_items(ask->object))
            webkit_option_menu_activate_item(ask->object, (guint)row);
        break;
    }
    case LARA_ASK_AUTH: {
        const char *password = strchr(text, '\n');
        if (!accepted || !password) break;
        g_autofree char *name = g_strndup(text, (gsize)(password - text));
        WebKitCredential *credential =
            webkit_credential_new(name, password + 1, WEBKIT_CREDENTIAL_PERSISTENCE_FOR_SESSION);
        webkit_authentication_request_authenticate(ask->object, credential);
        webkit_credential_free(credential);
        g_clear_object(&ask->object);
        break;
    }
    case LARA_ASK_NOTIFY:
        if (accepted) webkit_permission_request_allow(ask->object);
        else webkit_permission_request_deny(ask->object);
        g_clear_object(&ask->object);
        break;
    case LARA_ASK_FILE: {
        if (!accepted || !*text) break;
        const char *files[] = { text, NULL };
        webkit_file_chooser_request_select_files(ask->object, files);
        g_clear_object(&ask->object);
        break;
    }
    default:
        break;
    }
    g_object_set_data(G_OBJECT(web), "lara-ask", NULL);
}

/* ---- tooltips ---- */

/* Reports the title of what the pointer is over, from a world the page cannot reach. */
static const char tooltip_script[] =
    "(()=>{let last='';const tell=t=>{if(t!==last){last=t;webkit.messageHandlers.tooltip.postMessage(t)}};"
    "addEventListener('mouseover',e=>{let n=e.composedPath()[0],t='';"
    "for(;n;n=n.parentNode||n.host)if(n.nodeType===1&&n.hasAttribute('title')){t=n.getAttribute('title');break}"
    "tell(t.slice(0,500))},true);"
    "addEventListener('mouseout',e=>{if(!e.relatedTarget)tell('')},true);"
    "addEventListener('pagehide',()=>tell(''),true)})()";

static void on_tooltip(WebKitUserContentManager *content, JSCValue *value, gpointer data)
{
    (void)content;
    (void)data;
    g_autofree char *text = jsc_value_to_string(value);
    lara_send(LARA_TOOLTIP, pointed, 0, 0, 0, 0, text ? text : "", -1);
}

void lara_ask_pointer_over(uint32_t id) { pointed = id; }

/* ---- search suggestions ---- */

static SoupSession *http;
static GCancellable *suggesting;

static void on_suggestions(GObject *source, GAsyncResult *result, gpointer data)
{
    g_autoptr(GBytes) body = soup_session_send_and_read_finish(SOUP_SESSION(source), result, NULL);
    if (!body) return; /* cancelled by a newer one, or no network: no suggestions */
    gsize size;
    const char *bytes = g_bytes_get_data(body, &size);
    if (size && size <= TEXT_LIMIT)
        lara_send_bytes(LARA_SUGGESTIONS, 0, GPOINTER_TO_INT(data), 0, 0, 0, bytes, size, -1);
}

void lara_ask_suggest(int serial, const char *url)
{
    if (!g_str_has_prefix(url, "https://")) return;
    if (suggesting) g_cancellable_cancel(suggesting);
    g_clear_object(&suggesting);
    g_autoptr(SoupMessage) message = soup_message_new("GET", url);
    if (!message) return;
    if (!http) http = soup_session_new_with_options("timeout", 5, "user-agent", "Lara/1.0", NULL);
    suggesting = g_cancellable_new();
    soup_session_send_and_read_async(http, message, G_PRIORITY_DEFAULT, suggesting, on_suggestions,
                                     GINT_TO_POINTER(serial));
}

void lara_ask_clear(void)
{
    webkit_website_data_manager_clear(webkit_network_session_get_website_data_manager(session),
                                      WEBKIT_WEBSITE_DATA_ALL, 0, NULL, NULL, NULL);
}

/* ---- setup ---- */

static void on_load(WebKitWebView *web, WebKitLoadEvent event)
{
    if (event != WEBKIT_LOAD_STARTED) return;
    ask_drop(web);
    /* the shape the page before asked for does not hold for the next one */
    lara_send(LARA_CURSOR, id_of(web), 0, 0, 0, 0, "default", -1);
}

static void on_terminated(WebKitWebView *web) { ask_drop(web); }

void lara_ask_attach(WebKitWebView *web, uint32_t id)
{
    g_object_set_data(G_OBJECT(web), "lara-id", GUINT_TO_POINTER(id));
    g_signal_connect(web, "script-dialog", G_CALLBACK(on_dialog), NULL);
    g_signal_connect(web, "show-option-menu", G_CALLBACK(on_option_menu), NULL);
    g_signal_connect(web, "authenticate", G_CALLBACK(on_authenticate), NULL);
    g_signal_connect(web, "run-file-chooser", G_CALLBACK(on_file_chooser), NULL);
    g_signal_connect(web, "permission-request", G_CALLBACK(on_permission), NULL);
    g_signal_connect(web, "load-changed", G_CALLBACK(on_load), NULL);
    g_signal_connect(web, "web-process-terminated", G_CALLBACK(on_terminated), NULL);
}

void lara_ask_init(WebKitNetworkSession *network, WebKitUserContentManager *content)
{
    session = network;
    g_signal_connect(content, "script-message-received::tooltip", G_CALLBACK(on_tooltip), NULL);
    webkit_user_content_manager_register_script_message_handler(content, "tooltip", WORLD);
    WebKitUserScript *script = webkit_user_script_new_for_world(
        tooltip_script, WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, WORLD,
        NULL, NULL);
    webkit_user_content_manager_add_script(content, script);
    webkit_user_script_unref(script);
}
