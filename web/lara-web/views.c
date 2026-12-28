/* The web views (one per tab), what they report, the input they get, and downloads. */
#include <string.h>

#include "lara-web.h"

struct view {
    uint32_t id;
    WebKitWebView *web;
    gboolean finding;       /* the find controller's signals are connected */
    gboolean on_gpu;        /* made while pages draw on the GPU, and not yet loaded again without it */
};

struct download {
    int id;
    WebKitDownload *webkit; /* NULL once over */
    char *uri, *name;
    gboolean failed;
    gboolean refused;       /* the Downloads folder was not allowed */
    char *suggested;        /* the server's name, while lara is asked about the folder */
    gint64 sent;            /* when progress was last told */
};

static WPEDisplay *display;
static WebKitNetworkSession *session;
static WebKitSettings *settings;
static GHashTable *views;     /* id -> struct view */
static GHashTable *downloads; /* id -> struct download */
static uint32_t last_opened = LARA_OPENED_BASE;
static int last_download;

static struct view *view_of(uint32_t id) { return g_hash_table_lookup(views, GUINT_TO_POINTER(id)); }

/* ---- what a view reports ---- */

static void send_history(struct view *view)
{
    lara_send(LARA_HISTORY, view->id, webkit_web_view_can_go_back(view->web),
              webkit_web_view_can_go_forward(view->web), 0, 0, NULL, -1);
}

static void on_title(WebKitWebView *web, GParamSpec *spec, struct view *view)
{
    (void)spec;
    const char *title = webkit_web_view_get_title(web);
    lara_send(LARA_TITLE, view->id, 0, 0, 0, 0, title ? title : "", -1);
}

static void on_uri(WebKitWebView *web, GParamSpec *spec, struct view *view)
{
    (void)spec;
    const char *uri = webkit_web_view_get_uri(web);
    lara_send(LARA_URL, view->id, 0, 0, 0, 0, uri ? uri : "", -1);
    send_history(view);
}

/* ---- page icons ---- */

/* The pixel of a WebKit image (Skia's N32: 0xAARRGGBB premultiplied on little-endian machines). */
static uint32_t image_pixel(const uint8_t *data, unsigned stride, int x, int y)
{
    uint32_t p;
    memcpy(&p, data + (size_t)y * stride + (size_t)x * 4, 4);
    return p;
}

/* side x side pixels of the image, each the mean of 4 x 4 samples, alpha no longer multiplied in. */
static void icon_shrink(WebKitImage *image, uint32_t *out, int side)
{
    int w = webkit_image_get_width(image), h = webkit_image_get_height(image);
    unsigned stride = webkit_image_get_stride(image);
    gsize size;
    const uint8_t *data = g_bytes_get_data(webkit_image_as_bytes(image), &size);
    if (w <= 0 || h <= 0 || size < (gsize)(h - 1) * stride + (gsize)w * 4) return;
    for (int y = 0; y < side; y++)
        for (int x = 0; x < side; x++) {
            unsigned sum[4] = { 0 };
            for (int j = 0; j < 4; j++)
                for (int i = 0; i < 4; i++) {
                    int sx = (x * 4 + i) * w / (side * 4), sy = (y * 4 + j) * h / (side * 4);
                    uint32_t p = image_pixel(data, stride, sx, sy);
                    for (int c = 0; c < 4; c++) sum[c] += p >> (c * 8) & 0xFF;
                }
            unsigned a = sum[3] / 16, rgb = 0;
            for (int c = 0; c < 3; c++) {
                unsigned v = a ? sum[c] / 16 * 255 / a : 0;
                rgb |= (v > 255 ? 255 : v) << (c * 8);
            }
            out[y * side + x] = a << 24 | rgb;
        }
}

/* The page's icons changed (WebKit fills them in once a page's icons have loaded or are known): the smallest at
 * least as big as the tab's picture goes to lara, else the biggest. */
static void on_page_icons(WebKitWebView *web, GParamSpec *spec, struct view *view)
{
    (void)spec;
    WebKitImageList *list = webkit_web_view_get_page_icons(web);
    WebKitImage *best = NULL;
    for (gsize i = 0; list && i < webkit_image_list_get_length(list); i++) {
        WebKitImage *image = webkit_image_list_get(list, i);
        int side = MIN(webkit_image_get_width(image), webkit_image_get_height(image));
        int was = best ? MIN(webkit_image_get_width(best), webkit_image_get_height(best)) : 0;
        if (side > 0 && (!best || (side >= LARA_ICON_SIDE ? was < LARA_ICON_SIDE || side < was : side > was)))
            best = image;
    }
    if (!best) {
        lara_send(LARA_ICON, view->id, 0, 0, 0, 0, NULL, -1);
        return;
    }
    uint32_t pixels[LARA_ICON_SIDE * LARA_ICON_SIDE] = { 0 };
    icon_shrink(best, pixels, LARA_ICON_SIDE);
    lara_send_bytes(LARA_ICON, view->id, LARA_ICON_SIDE, 0, 0, 0, pixels, sizeof pixels, -1);
}

static void on_load_changed(WebKitWebView *web, WebKitLoadEvent event, struct view *view)
{
    (void)web;
    if (event == WEBKIT_LOAD_STARTED) lara_send(LARA_LOADING, view->id, 1, 0, 0, 0, NULL, -1);
    else if (event == WEBKIT_LOAD_COMMITTED) lara_send(LARA_LOADING, view->id, 2, 0, 0, 0, NULL, -1);
    else if (event == WEBKIT_LOAD_FINISHED) lara_send(LARA_LOADING, view->id, 0, 0, 0, 0, NULL, -1);
    send_history(view);
}

static gboolean on_load_failed(WebKitWebView *web, WebKitLoadEvent event, const char *uri, GError *error,
                               struct view *view)
{
    (void)web;
    (void)event;
    /* stopped by the user, or turned into a download: not a failure */
    if (g_error_matches(error, WEBKIT_NETWORK_ERROR, WEBKIT_NETWORK_ERROR_CANCELLED) ||
        g_error_matches(error, WEBKIT_POLICY_ERROR, WEBKIT_POLICY_ERROR_FRAME_LOAD_INTERRUPTED_BY_POLICY_CHANGE))
        return TRUE;
    g_debug("cannot load %s: %s (%s %d)", uri, error->message, g_quark_to_string(error->domain), error->code);
    lara_send(LARA_FAILED, view->id, 0, 0, 0, 0, uri, -1);
    return TRUE; /* lara draws its own view in place of the page */
}

static gboolean on_tls_failed(WebKitWebView *web, const char *uri, GTlsCertificate *certificate,
                              GTlsCertificateFlags flags, struct view *view)
{
    (void)web;
    (void)certificate;
    (void)flags;
    lara_send(LARA_FAILED, view->id, 1, 0, 0, 0, uri, -1);
    return TRUE;
}

static void on_crashed(WebKitWebView *web, WebKitWebProcessTerminationReason reason, struct view *view)
{
    /* A web process that dies while drawing on the GPU may have been killed by a lost or hung device: later web
     * processes draw in software, and each view that was on the GPU loads its page again, once. By its address, not
     * as a reload, which could send a form a second time. */
    if (reason == WEBKIT_WEB_PROCESS_CRASHED && view->on_gpu) {
        lara_use_software_drawing("a web process stopped while using the GPU");
        view->on_gpu = FALSE;
        const char *uri = webkit_web_view_get_uri(web);
        if (uri && *uri) {
            g_autofree char *page = g_strdup(uri);
            webkit_web_view_load_uri(web, page);
            return;
        }
    }
    lara_send(LARA_CRASHED, view->id, 0, 0, 0, 0, NULL, -1);
}

static void on_hover(WebKitWebView *web, WebKitHitTestResult *hit, guint modifiers, struct view *view)
{
    (void)web;
    (void)modifiers;
    const char *link = webkit_hit_test_result_context_is_link(hit) ? webkit_hit_test_result_get_link_uri(hit) : NULL;
    lara_send(LARA_LINK, view->id, 0, 0, 0, 0, link ? link : "", -1);
}

/* lara draws the menu: WebKit's own is never shown */
static gboolean on_context_menu(WebKitWebView *web, WebKitContextMenu *menu, WebKitHitTestResult *hit,
                                struct view *view)
{
    (void)web;
    (void)menu;
    int under = 0;
    const char *link = NULL, *picture = NULL;
    if (webkit_hit_test_result_context_is_link(hit)) under |= LARA_UNDER_LINK, link = webkit_hit_test_result_get_link_uri(hit);
    if (webkit_hit_test_result_context_is_image(hit)) under |= LARA_UNDER_PICTURE, picture = webkit_hit_test_result_get_image_uri(hit);
    if (webkit_hit_test_result_context_is_selection(hit)) under |= LARA_UNDER_SELECTION;
    if (webkit_hit_test_result_context_is_editable(hit)) under |= LARA_UNDER_FIELD;
    g_autofree char *text = g_strdup_printf("%s\n%s", link ? link : "", picture ? picture : "");
    lara_send(LARA_MENU, view->id, under, 0, 0, 0, text, -1);
    return TRUE;
}

/* Questions that lara cannot ask yet are refused, so that no page waits forever (docs/browser.md). */
static gboolean on_dialog(WebKitWebView *web, WebKitScriptDialog *dialog, struct view *view)
{
    (void)web;
    (void)dialog;
    (void)view;
    return TRUE; /* closed without an answer: alert ends, confirm and prompt say no */
}

static gboolean on_permission(WebKitWebView *web, WebKitPermissionRequest *request, struct view *view)
{
    (void)web;
    (void)view;
    webkit_permission_request_deny(request);
    return TRUE;
}

static gboolean on_file_chooser(WebKitWebView *web, WebKitFileChooserRequest *request, struct view *view)
{
    (void)web;
    (void)view;
    webkit_file_chooser_request_cancel(request);
    return TRUE;
}

static gboolean on_authenticate(WebKitWebView *web, WebKitAuthenticationRequest *request, struct view *view)
{
    (void)web;
    (void)view;
    webkit_authentication_request_cancel(request);
    return TRUE;
}

static struct view *view_new(uint32_t id, WebKitWebView *related);

/* A response that a page cannot show (a zip, a program, a file sent as "attachment") becomes a download. */
static gboolean on_policy(WebKitWebView *web, WebKitPolicyDecision *decision, WebKitPolicyDecisionType type,
                          struct view *view)
{
    (void)web, (void)view;
    if (type != WEBKIT_POLICY_DECISION_TYPE_RESPONSE) return FALSE;
    WebKitResponsePolicyDecision *response = WEBKIT_RESPONSE_POLICY_DECISION(decision);
    if (!webkit_response_policy_decision_is_main_frame_main_resource(response)) return FALSE;
    const char *disposition =
        soup_message_headers_get_one(webkit_uri_response_get_http_headers(
                                         webkit_response_policy_decision_get_response(response)),
                                     "Content-Disposition");
    gboolean attachment = disposition && !g_ascii_strncasecmp(disposition, "attachment", 10);
    if (!attachment && webkit_response_policy_decision_is_mime_type_supported(response)) return FALSE;
    webkit_policy_decision_download(decision);
    return TRUE;
}

/* Full screen of a page: WebKit fills the view with it, lara makes the window full screen around it. */
static gboolean on_enter_fullscreen(WebKitWebView *web, struct view *view)
{
    (void)web;
    lara_send(LARA_FULLSCREEN, view->id, 1, 0, 0, 0, NULL, -1);
    return FALSE;
}

static gboolean on_leave_fullscreen(WebKitWebView *web, struct view *view)
{
    (void)web;
    lara_send(LARA_FULLSCREEN, view->id, 0, 0, 0, 0, NULL, -1);
    return FALSE;
}

static WebKitWebView *on_create(WebKitWebView *web, WebKitNavigationAction *action, struct view *opener)
{
    (void)action;
    (void)opener;
    struct view *view = view_new(++last_opened, web);
    lara_send(LARA_OPENED, view->id, 0, 0, 0, 0, NULL, -1);
    return view->web;
}

static void on_close(WebKitWebView *web, struct view *view)
{
    (void)web;
    lara_send(LARA_CLOSED, view->id, 0, 0, 0, 0, NULL, -1);
}

static void view_free(gpointer data)
{
    struct view *view = data;
    g_signal_handlers_disconnect_by_data(view->web, view);
    g_object_unref(view->web);
    g_free(view);
}

static struct view *view_new(uint32_t id, WebKitWebView *related)
{
    struct view *view = g_new0(struct view, 1);
    view->on_gpu = lara_uses_gpu();
    view->id = id;
    view->web = related ? g_object_new(WEBKIT_TYPE_WEB_VIEW, "related-view", related, "settings", settings, NULL)
                        : g_object_new(WEBKIT_TYPE_WEB_VIEW, "display", display, "network-session", session,
                                       "settings", settings, NULL);
    g_signal_connect(view->web, "notify::title", G_CALLBACK(on_title), view);
    g_signal_connect(view->web, "notify::page-icons", G_CALLBACK(on_page_icons), view);
    g_signal_connect(view->web, "notify::uri", G_CALLBACK(on_uri), view);
    g_signal_connect(view->web, "load-changed", G_CALLBACK(on_load_changed), view);
    g_signal_connect(view->web, "load-failed", G_CALLBACK(on_load_failed), view);
    g_signal_connect(view->web, "load-failed-with-tls-errors", G_CALLBACK(on_tls_failed), view);
    g_signal_connect(view->web, "web-process-terminated", G_CALLBACK(on_crashed), view);
    g_signal_connect(view->web, "mouse-target-changed", G_CALLBACK(on_hover), view);
    g_signal_connect(view->web, "context-menu", G_CALLBACK(on_context_menu), view);
    g_signal_connect(view->web, "script-dialog", G_CALLBACK(on_dialog), view);
    g_signal_connect(view->web, "permission-request", G_CALLBACK(on_permission), view);
    g_signal_connect(view->web, "run-file-chooser", G_CALLBACK(on_file_chooser), view);
    g_signal_connect(view->web, "authenticate", G_CALLBACK(on_authenticate), view);
    g_signal_connect(view->web, "create", G_CALLBACK(on_create), view);
    g_signal_connect(view->web, "decide-policy", G_CALLBACK(on_policy), view);
    g_signal_connect(view->web, "enter-fullscreen", G_CALLBACK(on_enter_fullscreen), view);
    g_signal_connect(view->web, "leave-fullscreen", G_CALLBACK(on_leave_fullscreen), view);
    g_signal_connect(view->web, "close", G_CALLBACK(on_close), view);
    g_hash_table_insert(views, GUINT_TO_POINTER(id), view);
    return view;
}

/* ---- input ---- */

static guint32 event_time(void) { return (guint32)(g_get_monotonic_time() / 1000); }

static WPEModifiers modifiers_of(int held)
{
    WPEModifiers m = 0;
    if (held & LARA_MOD_SHIFT) m |= WPE_MODIFIER_KEYBOARD_SHIFT;
    if (held & LARA_MOD_CTRL) m |= WPE_MODIFIER_KEYBOARD_CONTROL;
    if (held & LARA_MOD_ALT) m |= WPE_MODIFIER_KEYBOARD_ALT;
    if (held & LARA_MOD_LEFT) m |= WPE_MODIFIER_POINTER_BUTTON1;
    if (held & LARA_MOD_MIDDLE) m |= WPE_MODIFIER_POINTER_BUTTON2;
    if (held & LARA_MOD_RIGHT) m |= WPE_MODIFIER_POINTER_BUTTON3;
    return m;
}

static void deliver(WPEView *view, WPEEvent *event)
{
    wpe_view_event(view, event);
    wpe_event_unref(event);
}

static void pointer(WPEView *view, const int32_t *value)
{
    int kind = value[0] & 0xff, button = (value[0] >> 8) & 0xff, clicks = (value[0] >> 16) & 0xff;
    double x = value[1], y = value[2];
    WPEModifiers m = modifiers_of(value[3]);
    guint wpe_button = button == LARA_BUTTON_LEFT ? WPE_BUTTON_PRIMARY
                     : button == LARA_BUTTON_MIDDLE ? WPE_BUTTON_MIDDLE
                     : button == LARA_BUTTON_RIGHT ? WPE_BUTTON_SECONDARY : 0;
    if (kind == LARA_PTR_DOWN || kind == LARA_PTR_UP)
        deliver(view, wpe_event_pointer_button_new(kind == LARA_PTR_DOWN ? WPE_EVENT_POINTER_DOWN : WPE_EVENT_POINTER_UP,
                                                   view, WPE_INPUT_SOURCE_MOUSE, event_time(), m, wpe_button, x, y,
                                                   kind == LARA_PTR_DOWN ? (guint)clicks : 0));
    else
        deliver(view, wpe_event_pointer_move_new(kind == LARA_PTR_LEAVE ? WPE_EVENT_POINTER_LEAVE : WPE_EVENT_POINTER_MOVE,
                                                 view, WPE_INPUT_SOURCE_MOUSE, event_time(), m, x, y, 0, 0));
}

static void key(WPEView *view, const int32_t *value)
{
    guint keyval = (guint)value[1], keycode = 0;
    WPEKeymapEntry *entries = NULL;
    guint n = 0;
    /* the key that types it on the keyboard's layout; pages that read the physical key need it */
    if (wpe_keymap_get_entries_for_keyval(wpe_display_get_keymap(display), keyval, &entries, &n) && n)
        keycode = entries[0].keycode;
    g_free(entries);
    deliver(view, wpe_event_keyboard_new(value[0] ? WPE_EVENT_KEYBOARD_KEY_DOWN : WPE_EVENT_KEYBOARD_KEY_UP, view,
                                         WPE_INPUT_SOURCE_KEYBOARD, event_time(), modifiers_of(value[2]), keycode,
                                         keyval));
}

/* ---- find in page ---- */

static void on_counted(WebKitFindController *finder, guint count, struct view *view)
{
    (void)finder;
    lara_send(LARA_FOUND, view->id, (int)MIN(count, G_MAXINT), 0, 0, 0, NULL, -1);
}

static void on_not_found(WebKitFindController *finder, struct view *view)
{
    (void)finder;
    lara_send(LARA_FOUND, view->id, 0, 0, 0, 0, NULL, -1);
}

static void find(struct view *view, int what, const char *text)
{
    WebKitFindController *finder = webkit_web_view_get_find_controller(view->web);
    if (!view->finding) {
        view->finding = TRUE;
        g_signal_connect(finder, "counted-matches", G_CALLBACK(on_counted), view);
        g_signal_connect(finder, "failed-to-find-text", G_CALLBACK(on_not_found), view);
    }
    const guint32 options = WEBKIT_FIND_OPTIONS_CASE_INSENSITIVE | WEBKIT_FIND_OPTIONS_WRAP_AROUND;
    switch (what) {
    case LARA_FIND_TEXT:
        if (!text || !*text) {
            webkit_find_controller_search_finish(finder);
            break;
        }
        webkit_find_controller_search(finder, text, options, G_MAXUINT);
        webkit_find_controller_count_matches(finder, text, options, G_MAXUINT);
        break;
    case LARA_FIND_NEXT:     webkit_find_controller_search_next(finder); break;
    case LARA_FIND_PREVIOUS: webkit_find_controller_search_previous(finder); break;
    default:                 webkit_find_controller_search_finish(finder); break;
    }
}

/* ---- downloads ---- */

static void send_download(struct download *d, int status, const char *error)
{
    guint64 received = 0, total = 0;
    if (d->webkit) {
        received = webkit_download_get_received_data_length(d->webkit);
        WebKitURIResponse *response = webkit_download_get_response(d->webkit);
        if (response) total = webkit_uri_response_get_content_length(response);
    }
    g_autofree char *text = g_strdup_printf("%s\n%s", d->name ? d->name : "", error ? error : "");
    /* KiB rounded up: a small file that came is not "0B" */
    lara_send(LARA_DOWNLOAD, 0, d->id, status, (int)MIN((received + 1023) / 1024, G_MAXINT),
              (int)MIN((total + 1023) / 1024, G_MAXINT),
              text, -1);
}

/* A name from a server, made a visible file of the download folder that replaces nothing: "name (1).ext". */
static char *free_path(const char *folder, const char *suggested)
{
    g_autofree char *base = g_path_get_basename(suggested && *suggested ? suggested : "download");
    const char *visible = base;
    while (*visible == '.' || *visible == G_DIR_SEPARATOR) visible++;
    if (!*visible) visible = "download";
    const char *dot = strrchr(visible, '.');
    int stem = dot && dot != visible ? (int)(dot - visible) : (int)strlen(visible);
    for (int i = 0; i < 1000; i++) {
        g_autofree char *name = i ? g_strdup_printf("%.*s (%d)%s", stem, visible, i, visible + stem) : g_strdup(visible);
        char *path = g_build_filename(folder, name, NULL);
        if (!g_file_test(path, G_FILE_TEST_EXISTS)) return path;
        g_free(path);
    }
    return NULL;
}

static void set_destination(struct download *d, const char *folder)
{
    g_mkdir_with_parents(folder, 0700);
    g_autofree char *path = free_path(folder, d->suggested);
    g_clear_pointer(&d->suggested, g_free);
    if (!path) {
        webkit_download_cancel(d->webkit);
        return;
    }
    g_free(d->name);
    d->name = g_path_get_basename(path);
    webkit_download_set_destination(d->webkit, path);
    send_download(d, LARA_DOWNLOAD_RUNNING, NULL);
}

/* The Downloads folder needs the user's permission, which only lara can ask for: the destination is set when it
 * answers (LARA_FOLDER); WebKit waits, as the handler returns TRUE without one. */
static gboolean on_destination(WebKitDownload *webkit, const char *suggested, struct download *d)
{
    (void)webkit;
    g_free(d->suggested);
    d->suggested = g_strdup(suggested);
    const char *set = g_getenv("XDG_DOWNLOAD_DIR");
    if (set && *set) set_destination(d, set);
    else lara_send(LARA_WHERE, 0, d->id, 0, 0, 0, NULL, -1);
    return TRUE;
}

static void folder_answered(struct download *d, gboolean allowed)
{
    if (!d || !d->webkit || !d->suggested) return;
    if (allowed) {
        g_autofree char *folder = g_build_filename(g_get_home_dir(), "Downloads", NULL);
        set_destination(d, folder);
        return;
    }
    if (!d->name) d->name = g_path_get_basename(d->suggested && *d->suggested ? d->suggested : "download");
    g_clear_pointer(&d->suggested, g_free);
    d->refused = TRUE;
    webkit_download_cancel(d->webkit);
}

static void on_received(WebKitDownload *webkit, guint64 length, struct download *d)
{
    (void)webkit;
    (void)length;
    gint64 now = g_get_monotonic_time();
    if (now - d->sent < 250 * 1000) return;
    d->sent = now;
    send_download(d, LARA_DOWNLOAD_RUNNING, NULL);
}

static void on_download_failed(WebKitDownload *webkit, GError *error, struct download *d)
{
    (void)webkit;
    d->failed = TRUE;
    if (d->refused) {
        send_download(d, LARA_DOWNLOAD_FAILED, "No permission for the Downloads folder");
        return;
    }
    gboolean stopped = g_error_matches(error, WEBKIT_DOWNLOAD_ERROR, WEBKIT_DOWNLOAD_ERROR_CANCELLED_BY_USER);
    send_download(d, stopped ? LARA_DOWNLOAD_STOPPED : LARA_DOWNLOAD_FAILED, stopped ? NULL : error->message);
}

static void on_download_over(WebKitDownload *webkit, struct download *d)
{
    if (!d->failed) send_download(d, LARA_DOWNLOAD_DONE, NULL);
    g_signal_handlers_disconnect_by_data(webkit, d);
    g_clear_object(&d->webkit);
}

static void download_follow(struct download *d, WebKitDownload *webkit)
{
    d->webkit = g_object_ref(webkit);
    d->failed = d->refused = FALSE;
    g_signal_connect(webkit, "decide-destination", G_CALLBACK(on_destination), d);
    g_signal_connect(webkit, "received-data", G_CALLBACK(on_received), d);
    g_signal_connect(webkit, "failed", G_CALLBACK(on_download_failed), d);
    g_signal_connect(webkit, "finished", G_CALLBACK(on_download_over), d);
}

static struct download *retrying;

static void on_download_started(WebKitNetworkSession *from, WebKitDownload *webkit, gpointer data)
{
    (void)from;
    (void)data;
    struct download *d = retrying;
    if (!d) {
        d = g_new0(struct download, 1);
        d->id = ++last_download;
        d->uri = g_strdup(webkit_uri_request_get_uri(webkit_download_get_request(webkit)));
        g_hash_table_insert(downloads, GINT_TO_POINTER(d->id), d);
    }
    retrying = NULL;
    download_follow(d, webkit);
}

static void download_again(struct download *d)
{
    if (!d || d->webkit) return;
    retrying = d; /* "download-started" is emitted before the call returns */
    g_autoptr(WebKitDownload) webkit = webkit_network_session_download_uri(session, d->uri);
    if (retrying) on_download_started(session, webkit, NULL);
}

/* ---- messages of lara ---- */

void lara_views_handle(const struct lara_header *h, const char *text)
{
    const int32_t *v = h->value;
    if (h->type == LARA_CREATE) {
        if (!view_of(h->view) && h->view && h->view < LARA_OPENED_BASE) {
            WPEView *wpe = webkit_web_view_get_wpe_view(view_new(h->view, NULL)->web);
            lara_view_resize(wpe, h->view, v[0], v[1]);
        }
        return;
    }
    if (h->type == LARA_THEME) {
        wpe_settings_set_boolean(wpe_display_get_settings(display), WPE_SETTING_DARK_MODE, v[0] != 0,
                                 WPE_SETTINGS_SOURCE_APPLICATION, NULL);
        return;
    }
    if (h->type == LARA_FOLDER) {
        folder_answered(g_hash_table_lookup(downloads, GINT_TO_POINTER(v[0])), v[1] != 0);
        return;
    }
    if (h->type == LARA_CANCEL || h->type == LARA_RETRY) {
        struct download *d = g_hash_table_lookup(downloads, GINT_TO_POINTER(v[0]));
        if (h->type == LARA_RETRY) download_again(d);
        else if (d && d->webkit) webkit_download_cancel(d->webkit);
        return;
    }
    struct view *view = view_of(h->view);
    if (!view) return;
    WebKitWebView *web = view->web;
    WPEView *wpe = webkit_web_view_get_wpe_view(web);
    switch (h->type) {
    case LARA_DESTROY:   g_hash_table_remove(views, GUINT_TO_POINTER(h->view)); break;
    case LARA_ADOPT:
    case LARA_RESIZE:    lara_view_resize(wpe, view->id, v[0], v[1]); break;
    case LARA_SHOW:
        wpe_view_set_visible(wpe, v[0] != 0);
        if (v[0]) wpe_view_map(wpe);
        else wpe_view_unmap(wpe);
        break;
    case LARA_FOCUS:
        if (v[0]) wpe_view_focus_in(wpe);
        else wpe_view_focus_out(wpe);
        break;
    case LARA_LOAD:      webkit_web_view_load_uri(web, text); break;
    case LARA_GO: {
        WebKitBackForwardList *list = webkit_web_view_get_back_forward_list(web);
        WebKitBackForwardListItem *item = webkit_back_forward_list_get_nth_item(list, v[0]);
        if (item) webkit_web_view_go_to_back_forward_list_item(web, item);
        break;
    }
    case LARA_RELOAD:    webkit_web_view_reload(web); break;
    case LARA_STOP:      webkit_web_view_stop_loading(web); break;
    case LARA_FIND:      find(view, v[0], text); break;
    case LARA_ZOOM: webkit_web_view_set_zoom_level(web, CLAMP(v[0], 25, 500) / 100.0); break;
    case LARA_UNFULLSCREEN:
        webkit_web_view_evaluate_javascript(web, "document.fullscreenElement && document.exitFullscreen()", -1, NULL,
                                            NULL, NULL, NULL, NULL);
        break;
    case LARA_POINTER:   pointer(wpe, v); break;
    case LARA_SCROLL:
        /* WPE counts up and left as positive; one notch is one discrete step */
        deliver(wpe, wpe_event_scroll_new(wpe, WPE_INPUT_SOURCE_MOUSE, event_time(), modifiers_of(v[3]), -v[0], -v[1],
                                          FALSE, FALSE, v[2] & 0xffff, (v[2] >> 16) & 0xffff));
        break;
    case LARA_KEY:       key(wpe, v); break;
    case LARA_EDIT: {
        static const char *const commands[] = { WEBKIT_EDITING_COMMAND_CUT, WEBKIT_EDITING_COMMAND_COPY,
                                                WEBKIT_EDITING_COMMAND_PASTE, WEBKIT_EDITING_COMMAND_SELECT_ALL };
        if (v[0] >= 0 && v[0] < (int)G_N_ELEMENTS(commands)) webkit_web_view_execute_editing_command(web, commands[v[0]]);
        break;
    }
    case LARA_CLIPBOARD:  lara_clipboard_set(display, text); break;
    case LARA_FRAME_DONE: lara_view_frame_done(wpe); break;
    case LARA_SAVE: {
        g_autoptr(WebKitDownload) download = webkit_web_view_download_uri(web, text);
        break;
    }
    }
}

/* WebKit's own user agent, so that its version follows the engine, with two changes: the system's name, which
 * WebKit takes from uname() ("c3os" on SenOS), reads "Linux", as sites expect, and " Lara/1.0" is at the end
 * (docs/browser.md). */
static void set_user_agent(WebKitSettings *of)
{
    const char *standard = webkit_settings_get_user_agent(of);
    const char *open = strstr(standard, "(X11; "), *system = open ? open + strlen("(X11; ") : NULL;
    const char *space = system ? strchr(system, ' ') : NULL;
    g_autofree char *agent = space
        ? g_strdup_printf("%.*sLinux%s Lara/1.0", (int)(system - standard), standard, space)
        : g_strdup_printf("%s Lara/1.0", standard);
    webkit_settings_set_user_agent(of, agent);
}

void lara_views_init(WPEDisplay *wpe_display, const char *data_dir, const char *cache_dir)
{
    display = wpe_display;
    session = webkit_network_session_new(data_dir, cache_dir);
    g_autofree char *cookies = g_build_filename(data_dir, "cookies.sqlite", NULL);
    webkit_cookie_manager_set_persistent_storage(webkit_network_session_get_cookie_manager(session), cookies,
                                                 WEBKIT_COOKIE_PERSISTENT_STORAGE_SQLITE);
    g_signal_connect(session, "download-started", G_CALLBACK(on_download_started), NULL);
    /* the web views' page icons need the database */
    webkit_website_data_manager_set_favicons_enabled(webkit_network_session_get_website_data_manager(session), TRUE);
    settings = webkit_settings_new();
    set_user_agent(settings);
    views = g_hash_table_new_full(NULL, NULL, NULL, view_free);
    downloads = g_hash_table_new(NULL, NULL);
}
