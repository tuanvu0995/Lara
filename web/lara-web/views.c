/* The web views (one per tab), what they report and the input they get. */
#include <string.h>

#include "lara-web.h"

struct view {
    uint32_t id;
    WebKitWebView *web;
    gboolean finding;       /* the find controller's signals are connected */
    gboolean on_gpu;        /* made while pages draw on the GPU, and not yet loaded again without it */
    gboolean private;
    WebKitWebViewSessionState *asleep; /* the history of a view whose page was given up; web is then NULL */
    /* What decides whether the page may be given up, and what is put back when it is loaded again. */
    uint32_t family;        /* views opened by a page share its web process */
    unsigned doze;          /* the number of the sleep being looked into; 0 for none */
    int acted;              /* since the page came: 1 clicked in, 2 typed in */
    gboolean posted;        /* the page answers a form that was sent: loading it again would send it again */
    char *post;             /* the address of a POST that is loading */
    char *address;          /* of the document that is committed */
    gboolean muted;
    int zoom;               /* percent; 0: as made */
    gboolean scroll_back;   /* to scroll_x, scroll_y once the page is there again */
    double scroll_x, scroll_y;
};

static WPEDisplay *display;
static WebKitNetworkSession *session;
/* The private windows' session, which keeps nothing on disk; it ends with the last private view. */
static WebKitNetworkSession *private_session;
static int private_views;
static WebKitSettings *settings;
static WebKitSettings *popup_settings; /* the same, and pages may open windows by themselves */
static WebKitUserContentManager *content;
static GHashTable *views; /* id -> struct view */
static uint32_t last_opened = LARA_OPENED_BASE;

static struct view *view_of(uint32_t id) { return g_hash_table_lookup(views, GUINT_TO_POINTER(id)); }

/* The view of the user's last click or key, and when: a sign-in script's message is taken as that view's only for
 * a little while after it (the script speaks only in answer to such an event). */
#define ACTING_MS 2000
static uint32_t acting_view;
static gint64 acting_since;

static void acting(uint32_t id)
{
    acting_view = id;
    acting_since = g_get_monotonic_time();
}

gboolean lara_views_acting(uint32_t *id, const char **address, double *zoom)
{
    struct view *view = view_of(acting_view);
    /* a private window neither saves nor fills */
    if (!view || !view->web || view->private || !view->address ||
        g_get_monotonic_time() - acting_since > ACTING_MS * G_TIME_SPAN_MILLISECOND)
        return FALSE;
    *id = view->id;
    *address = view->address;
    *zoom = webkit_web_view_get_zoom_level(view->web);
    return TRUE;
}

const char *lara_views_address(uint32_t id, const WebKitWebView *web)
{
    struct view *view = view_of(id);
    return view && view->web == web ? view->address : NULL;
}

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

/* Whether the page now shown may open windows by itself. */
static void apply_popups(WebKitWebView *web)
{
    WebKitSettings *wanted = lara_sites_popups(webkit_web_view_get_uri(web)) ? popup_settings : settings;
    if (webkit_web_view_get_settings(web) != wanted) webkit_web_view_set_settings(web, wanted);
}

static void on_load_changed(WebKitWebView *web, WebKitLoadEvent event, struct view *view)
{
    if (event == WEBKIT_LOAD_COMMITTED) {
        apply_popups(web);
        view->acted = 0;
        g_free(view->address);
        view->address = g_strdup(webkit_web_view_get_uri(web));
        view->posted = view->post && !g_strcmp0(view->post, webkit_web_view_get_uri(web));
        g_clear_pointer(&view->post, g_free);
    }
    if (event == WEBKIT_LOAD_FINISHED && view->scroll_back) {
        view->scroll_back = FALSE;
        g_autofree char *script = g_strdup_printf("if (!window.scrollX && !window.scrollY) window.scrollTo(%d, %d)",
                                                  (int)view->scroll_x, (int)view->scroll_y);
        webkit_web_view_evaluate_javascript(web, script, -1, "lara", NULL, NULL, NULL, NULL);
    }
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

struct menu_ask {
    uint32_t view;
    int under;
    char *text; /* the addresses */
};

static void send_menu(struct menu_ask *ask, const char *selection)
{
    g_autofree char *text = g_strconcat(ask->text, selection, NULL);
    lara_send(LARA_MENU, ask->view, ask->under, 0, 0, 0, text, -1);
    g_free(ask->text);
    g_free(ask);
}

static void on_selection(GObject *web, GAsyncResult *result, gpointer data)
{
    g_autoptr(JSCValue) value = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(web), result, NULL);
    g_autofree char *selection = value && jsc_value_is_string(value) ? jsc_value_to_string(value) : NULL;
    send_menu(data, selection ? selection : "");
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
    struct menu_ask *ask = g_new0(struct menu_ask, 1);
    ask->view = view->id;
    ask->under = under;
    ask->text = g_strdup_printf("%s\n%s\n", link ? link : "", picture ? picture : "");
    /* the selected words are asked of the page, in the world of our own scripts */
    if (under & LARA_UNDER_SELECTION)
        webkit_web_view_evaluate_javascript(web, "window.getSelection().toString().slice(0,200)", -1, "lara", NULL,
                                            NULL, on_selection, ask);
    else send_menu(ask, "");
    return TRUE;
}

static struct view *view_new(uint32_t id, WebKitWebView *related, gboolean private);
static void view_make_web(struct view *view, WebKitWebView *related);

/* A response that a page cannot show (a zip, a program, a file sent as "attachment") becomes a download. */
static gboolean on_policy(WebKitWebView *web, WebKitPolicyDecision *decision, WebKitPolicyDecisionType type,
                          struct view *view)
{
    if (type == WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION) {
        /* by the address the page goes to: what it may do by itself there */
        WebKitNavigationAction *action =
            webkit_navigation_policy_decision_get_navigation_action(WEBKIT_NAVIGATION_POLICY_DECISION(decision));
        WebKitURIRequest *request = webkit_navigation_action_get_request(action);
        const char *uri = webkit_uri_request_get_uri(request);
        /* a form being sent: known as the page's own when its address is the one that arrives */
        if (!g_strcmp0(webkit_uri_request_get_http_method(request), "POST")) {
            g_free(view->post);
            view->post = g_strdup(uri);
        }
        lara_sites_navigate(decision, uri);
        return TRUE;
    }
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
    struct view *view = view_new(++last_opened, web, opener->private);
    view->family = opener->family;
    lara_send(LARA_OPENED, view->id, 0, 0, 0, 0, NULL, -1);
    return view->web;
}

static void on_close(WebKitWebView *web, struct view *view)
{
    (void)web;
    lara_send(LARA_CLOSED, view->id, 0, 0, 0, 0, NULL, -1);
}

static void on_audio(WebKitWebView *web, GParamSpec *spec, struct view *view)
{
    (void)spec;
    lara_send(LARA_AUDIO, view->id, webkit_web_view_is_playing_audio(web), webkit_web_view_get_is_muted(web), 0, 0,
              NULL, -1);
}

static void view_let_go(struct view *view)
{
    if (!view->web) return;
    g_signal_handlers_disconnect_by_data(view->web, view);
    view->finding = FALSE; /* the find controller goes with the web view */
    g_clear_pointer(&view->address, g_free);
    g_clear_object(&view->web);
}

static void view_free(gpointer data)
{
    struct view *view = data;
    view_let_go(view);
    g_clear_pointer(&view->asleep, webkit_web_view_session_state_unref);
    g_free(view->post);
    g_free(view->address);
    if (view->private && !--private_views) g_clear_object(&private_session);
    g_free(view);
}

static WebKitNetworkSession *private_network(void)
{
    if (!private_session) {
        private_session = webkit_network_session_new_ephemeral();
        lara_downloads_follow(private_session);
        webkit_website_data_manager_set_favicons_enabled(
            webkit_network_session_get_website_data_manager(private_session), TRUE);
    }
    return private_session;
}

/* A web view for `view`; related: the view whose page opened it, which then shares its session. */
static void view_make_web(struct view *view, WebKitWebView *related)
{
    view->web = related ? g_object_new(WEBKIT_TYPE_WEB_VIEW, "related-view", related, "settings", settings,
                                       "user-content-manager", content, NULL)
                        : g_object_new(WEBKIT_TYPE_WEB_VIEW, "display", display, "network-session",
                                       view->private ? private_network() : session,
                                       "settings", settings, "user-content-manager", content, NULL);
    g_signal_connect(view->web, "notify::title", G_CALLBACK(on_title), view);
    g_signal_connect(view->web, "notify::is-playing-audio", G_CALLBACK(on_audio), view);
    g_signal_connect(view->web, "notify::is-muted", G_CALLBACK(on_audio), view);
    g_signal_connect(view->web, "notify::page-icons", G_CALLBACK(on_page_icons), view);
    g_signal_connect(view->web, "notify::uri", G_CALLBACK(on_uri), view);
    g_signal_connect(view->web, "load-changed", G_CALLBACK(on_load_changed), view);
    g_signal_connect(view->web, "load-failed", G_CALLBACK(on_load_failed), view);
    g_signal_connect(view->web, "load-failed-with-tls-errors", G_CALLBACK(on_tls_failed), view);
    g_signal_connect(view->web, "web-process-terminated", G_CALLBACK(on_crashed), view);
    g_signal_connect(view->web, "mouse-target-changed", G_CALLBACK(on_hover), view);
    g_signal_connect(view->web, "context-menu", G_CALLBACK(on_context_menu), view);
    g_signal_connect(view->web, "create", G_CALLBACK(on_create), view);
    g_signal_connect(view->web, "decide-policy", G_CALLBACK(on_policy), view);
    g_signal_connect(view->web, "enter-fullscreen", G_CALLBACK(on_enter_fullscreen), view);
    g_signal_connect(view->web, "leave-fullscreen", G_CALLBACK(on_leave_fullscreen), view);
    g_signal_connect(view->web, "close", G_CALLBACK(on_close), view);
    lara_ask_attach(view->web, view->id);
    lara_sites_attach(view->web, view->id);
}

static struct view *view_new(uint32_t id, WebKitWebView *related, gboolean private)
{
    struct view *view = g_new0(struct view, 1);
    view->on_gpu = lara_uses_gpu();
    view->id = id;
    view->private = private;
    view->family = id;
    if (private) private_views++;
    view_make_web(view, related);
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

/* WebKit multiplies the precise deltas of a touchpad by this (WebEventFactoryWPE.cpp) */
#define TOUCHPAD_FACTOR 2.5

/* A trackpad's travel, which the page moves by at once. No "stop" is sent: the system adds the momentum itself,
 * and WebKit would add its own after one. */
static void swipe(WPEView *view, const int32_t *value)
{
    deliver(view, wpe_event_scroll_new(view, WPE_INPUT_SOURCE_TOUCHPAD, event_time(), modifiers_of(value[3]),
                                       -value[0] / TOUCHPAD_FACTOR, -value[1] / TOUCHPAD_FACTOR, TRUE, FALSE,
                                       value[2] & 0xffff, (value[2] >> 16) & 0xffff));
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

/* ---- saving a page ---- */

struct saving {
    uint32_t view;
    int id;
};

static void on_saved(GObject *web, GAsyncResult *result, gpointer data)
{
    struct saving *saving = data;
    gboolean saved = webkit_web_view_save_to_file_finish(WEBKIT_WEB_VIEW(web), result, NULL);
    lara_send(LARA_SAVED, saving->view, saving->id, saved, 0, 0, NULL, -1);
    g_free(saving);
}

/* The page as one file (MHTML), where lara can copy it from. */
static void save_page(struct view *view, int id, const char *path)
{
    struct saving *saving = g_new(struct saving, 1);
    *saving = (struct saving){ view->id, id };
    g_autoptr(GFile) file = g_file_new_for_path(path);
    webkit_web_view_save_to_file(view->web, file, WEBKIT_SAVE_MODE_MHTML, NULL, on_saved, saving);
}

/* ---- sleeping ---- */

/* Says "keep" when the page holds something that loading it again would lose (a window that opened it, fields the
 * user changed), else where it is scrolled to. %d: what the user did in it (struct view's acted). */
static const char sleep_script[] =
    "(() => {"
    "const acted = %d;"
    "if (window.opener) return 'keep';"
    "const changed = d => {"
    "  for (const e of d.querySelectorAll('input, textarea'))"
    "    if (!['hidden', 'button', 'submit', 'reset', 'image'].includes(e.type) &&"
    "        (e.type == 'checkbox' || e.type == 'radio' ? e.checked != e.defaultChecked"
    "         : e.type == 'file' ? e.files.length : e.value != e.defaultValue)) return true;"
    "  for (const e of d.querySelectorAll('select')) {"
    "    const options = [...e.options];"
    "    if (options.some(o => o.defaultSelected) ? options.some(o => o.selected != o.defaultSelected)"
    "        : !e.multiple && e.selectedIndex > 0 || e.multiple && e.selectedOptions.length) return true;"
    "  }"
    "  if (acted == 2) {"
    "    if (d.designMode == 'on') return true;"
    "    for (const e of d.querySelectorAll('[contenteditable]:not([contenteditable=false])'))"
    "      if (e.textContent.trim()) return true;"
    "  }"
    "  for (const f of d.querySelectorAll('iframe')) {"
    "    let inner = null;"
    "    try { inner = f.contentDocument; } catch (e) {}"
    "    if (inner ? changed(inner) : acted == 2 && d.activeElement == f) return true;"
    "  }"
    "  return false;"
    "};"
    "return acted && changed(document) ? 'keep' : window.scrollX + ' ' + window.scrollY;"
    "})()";

struct doze {
    uint32_t view;
    unsigned number;
};

static gboolean shares_process(const struct view *view)
{
    GHashTableIter all;
    struct view *other;
    g_hash_table_iter_init(&all, views);
    while (g_hash_table_iter_next(&all, NULL, (gpointer *)&other))
        if (other != view && other->web && other->family == view->family) return TRUE;
    return FALSE;
}

static void give_up_page(struct view *view)
{
    view->asleep = webkit_web_view_get_session_state(view->web);
    WebKitWebView *web = g_object_ref(view->web);
    view_let_go(view);
    /* Without this WebKit keeps the process for a later page, and its memory with it. */
    if (!shares_process(view)) webkit_web_view_terminate_web_process(web);
    g_object_unref(web);
}

static void on_dozing(GObject *web, GAsyncResult *result, gpointer data)
{
    struct doze *doze = data;
    g_autoptr(JSCValue) value = webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(web), result, NULL);
    g_autofree char *answer = value && jsc_value_is_string(value) ? jsc_value_to_string(value) : NULL;
    struct view *view = view_of(doze->view);
    /* not one that was closed or shown again meanwhile */
    if (view && view->doze == doze->number && view->web == WEBKIT_WEB_VIEW(web)) {
        view->doze = 0;
        gboolean sleeps = answer && strcmp(answer, "keep") != 0;
        if (sleeps) {
            char *end;
            view->scroll_x = g_ascii_strtod(answer, &end);
            view->scroll_y = g_ascii_strtod(end, NULL);
            give_up_page(view);
        }
        lara_send(LARA_SLEPT, view->id, sleeps, 0, 0, 0, NULL, -1);
    }
    g_free(doze);
}

static void sleep_view(struct view *view)
{
    static unsigned dozes;
    if (view->posted) {
        lara_send(LARA_SLEPT, view->id, 0, 0, 0, 0, NULL, -1);
        return;
    }
    struct doze *doze = g_new(struct doze, 1);
    *doze = (struct doze){ view->id, view->doze = ++dozes };
    g_autofree char *script = g_strdup_printf(sleep_script, view->acted);
    webkit_web_view_evaluate_javascript(view->web, script, -1, "lara", NULL, NULL, on_dozing, doze);
}

static void wake_view(struct view *view, int width, int height)
{
    view->doze = 0;
    if (!view->asleep) return;
    view->on_gpu = lara_uses_gpu();
    view_make_web(view, NULL);
    view->family = view->id;
    webkit_web_view_restore_session_state(view->web, view->asleep);
    g_clear_pointer(&view->asleep, webkit_web_view_session_state_unref);
    lara_view_resize(webkit_web_view_get_wpe_view(view->web), view->id, width, height);
    if (view->muted) webkit_web_view_set_is_muted(view->web, TRUE);
    if (view->zoom) webkit_web_view_set_zoom_level(view->web, view->zoom / 100.0);
    view->scroll_back = view->scroll_x || view->scroll_y;
    WebKitBackForwardListItem *item =
        webkit_back_forward_list_get_current_item(webkit_web_view_get_back_forward_list(view->web));
    if (item) webkit_web_view_go_to_back_forward_list_item(view->web, item);
}

/* ---- messages of lara ---- */

void lara_views_handle(const struct lara_header *h, const char *text)
{
    const int32_t *v = h->value;
    if (h->type == LARA_CREATE) {
        if (!view_of(h->view) && h->view && h->view < LARA_OPENED_BASE) {
            WPEView *wpe = webkit_web_view_get_wpe_view(view_new(h->view, NULL, v[2] != 0)->web);
            lara_view_resize(wpe, h->view, v[0], v[1]);
        }
        return;
    }
    if (h->type == LARA_THEME) {
        wpe_settings_set_boolean(wpe_display_get_settings(display), WPE_SETTING_DARK_MODE, v[0] != 0,
                                 WPE_SETTINGS_SOURCE_APPLICATION, NULL);
        return;
    }
    if (h->type == LARA_FOLDER || h->type == LARA_CANCEL || h->type == LARA_RETRY || h->type == LARA_PAUSE ||
        h->type == LARA_RESUME) {
        lara_downloads_handle(h, session, webkit_settings_get_user_agent(settings));
        return;
    }
    if (h->type == LARA_POLICY) {
        lara_sites_policy(text);
        GHashTableIter pages;
        struct view *page;
        g_hash_table_iter_init(&pages, views);
        while (g_hash_table_iter_next(&pages, NULL, (gpointer *)&page))
            if (page->web && webkit_web_view_get_uri(page->web)) apply_popups(page->web);
        return;
    }
    if (h->type == LARA_FILTER) {
        lara_sites_filter(v[0] != 0, v[1] != 0, text);
        return;
    }
    if (h->type == LARA_FETCH) {
        lara_sites_fetch(v[0], text);
        return;
    }
    if (h->type == LARA_CLEAR_SITE) {
        lara_sites_clear(text);
        return;
    }
    if (h->type == LARA_SUGGEST) {
        lara_ask_suggest(v[0], text);
        return;
    }
    if (h->type == LARA_CLEAR) {
        lara_ask_clear();
        return;
    }
    struct view *view = view_of(h->view);
    if (!view) return;
    if (h->type == LARA_WAKE) {
        wake_view(view, v[0], v[1]);
        return;
    }
    if (h->type == LARA_DESTROY) {
        g_hash_table_remove(views, GUINT_TO_POINTER(h->view));
        return;
    }
    /* kept for a sleeping view's next page */
    if (h->type == LARA_MUTE) view->muted = v[0] != 0;
    if (h->type == LARA_ZOOM) view->zoom = CLAMP(v[0], 25, 500);
    WebKitWebView *web = view->web;
    if (!web) return;
    WPEView *wpe = webkit_web_view_get_wpe_view(web);
    switch (h->type) {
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
    case LARA_ZOOM:      webkit_web_view_set_zoom_level(web, view->zoom / 100.0); break;
    case LARA_UNFULLSCREEN:
        webkit_web_view_evaluate_javascript(web, "document.fullscreenElement && document.exitFullscreen()", -1, NULL,
                                            NULL, NULL, NULL, NULL);
        break;
    case LARA_SLEEP:     sleep_view(view); break;
    case LARA_POINTER:
        if ((v[0] & 0xff) == LARA_PTR_DOWN && !view->acted) view->acted = 1;
        /* the press and its release make the click */
        if ((v[0] & 0xff) == LARA_PTR_DOWN || (v[0] & 0xff) == LARA_PTR_UP) acting(view->id);
        lara_ask_pointer_over(view->id);
        pointer(wpe, v);
        break;
    case LARA_ANSWER:    lara_ask_answer(web, h, text); break;
    case LARA_LOGIN_FILL:
        if (!view->private) lara_logins_fill(web, text);
        break;
    case LARA_LOGIN_CHECK: lara_logins_check(web, view->id); break;
    case LARA_MUTE:      webkit_web_view_set_is_muted(web, v[0] != 0); break;
    case LARA_SAVE_PAGE: save_page(view, v[0], text); break;
    case LARA_SCROLL:
        /* WPE counts up and left as positive; one notch is one discrete step */
        deliver(wpe, wpe_event_scroll_new(wpe, WPE_INPUT_SOURCE_MOUSE, event_time(), modifiers_of(v[3]), -v[0], -v[1],
                                          FALSE, FALSE, v[2] & 0xffff, (v[2] >> 16) & 0xffff));
        break;
    case LARA_SWIPE:
        swipe(wpe, v);
        break;
    case LARA_KEY:
        /* a character, or one taken away */
        if (v[0] && (v[1] < 0xff00 || v[1] == 0xff08 || v[1] == 0xffff)) view->acted = 2;
        acting(view->id);
        key(wpe, v);
        break;
    case LARA_EDIT: {
        static const char *const commands[] = { WEBKIT_EDITING_COMMAND_CUT, WEBKIT_EDITING_COMMAND_COPY,
                                                WEBKIT_EDITING_COMMAND_PASTE, WEBKIT_EDITING_COMMAND_SELECT_ALL };
        if (v[0] == LARA_EDIT_CUT || v[0] == LARA_EDIT_PASTE) view->acted = 2;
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
    lara_downloads_follow(session);
    /* the web views' page icons need the database */
    webkit_website_data_manager_set_favicons_enabled(webkit_network_session_get_website_data_manager(session), TRUE);
    settings = webkit_settings_new();
    set_user_agent(settings);
    popup_settings = webkit_settings_new();
    set_user_agent(popup_settings);
    webkit_settings_set_javascript_can_open_windows_automatically(popup_settings, TRUE);
    content = webkit_user_content_manager_new();
    lara_ask_init(session, content);
    lara_logins_init(content);
    lara_sites_init(session, content, cache_dir);
    views = g_hash_table_new_full(NULL, NULL, NULL, view_free);
}
