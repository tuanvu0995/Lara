/* lara-web: WebKit behind a socket. platform.c is the WPE platform (a display, its screen and clock, the views' pictures,
 * the clipboard), views.c the web views and downloads, main.c the socket. */
#pragma once
#include <wpe/webkit.h>
#include <wpe/wpe-platform.h>

#include "protocol.h"

/* main.c: a message to lara. Text longer than LARA_TEXT_MAX is cut; fd < 0 sends no descriptor. */
void lara_send(uint32_t type, uint32_t view, int a, int b, int c, int d, const char *text, int fd);
/* The same with bytes in place of the text. */
void lara_send_bytes(uint32_t type, uint32_t view, int a, int b, int c, int d, const void *bytes, size_t length,
                     int fd);

/* platform.c */
WPEDisplay *lara_display_new(void);
void lara_view_resize(WPEView *view, uint32_t id, int width, int height);
void lara_view_frame_done(WPEView *view);
void lara_clipboard_set(WPEDisplay *display, const char *text);

/* views.c */
gboolean lara_uses_gpu(void);
void lara_use_software_drawing(const char *reason);
void lara_views_init(WPEDisplay *display, const char *data_dir, const char *cache_dir);
void lara_views_handle(const struct lara_header *header, const char *text);

/* ask.c: what a page or server asks (dialogs, drop-down lists, sign-in, files), tooltips, search suggestions and
 * clearing the session's data. */
void lara_ask_init(WebKitNetworkSession *session, WebKitUserContentManager *content);
void lara_ask_attach(WebKitWebView *web, uint32_t id);
void lara_ask_answer(WebKitWebView *web, const struct lara_header *header, const char *text);
void lara_ask_pointer_over(uint32_t id);
void lara_ask_suggest(int serial, const char *url);
void lara_ask_clear(void);

/* logins.c: sign-in forms of https pages; what was sent, and the fill that lara asks for. */
void lara_logins_init(WebKitUserContentManager *content);
void lara_logins_fill(WebKitWebView *web, const char *text);
void lara_logins_check(WebKitWebView *web, uint32_t view);
/* views.c: the view that has just had a click or key of the user, its committed address and zoom; and the
 * committed address of a view that still is `web`, or NULL. */
gboolean lara_views_acting(uint32_t *view, const char **address, double *zoom);
const char *lara_views_address(uint32_t id, const WebKitWebView *web);

/* downloads.c: follows the downloads of a session; pause, resume, cancel, retry and the folder's answer. */
void lara_downloads_follow(WebKitNetworkSession *session);
void lara_downloads_handle(const struct lara_header *header, WebKitNetworkSession *fallback, const char *agent);

/* sites.c: pop-ups and autoplay by host, web notifications, the content filter, the block lists and one site's
 * data. */
void lara_sites_init(WebKitNetworkSession *session, WebKitUserContentManager *content, const char *cache_dir);
void lara_sites_attach(WebKitWebView *web, uint32_t id);
void lara_sites_policy(const char *text);
gboolean lara_sites_popups(const char *uri);
void lara_sites_navigate(WebKitPolicyDecision *decision, const char *uri);
void lara_sites_filter(gboolean on, gboolean changed, const char *path);
void lara_sites_fetch(int serial, const char *text);
void lara_sites_clear(const char *host);
