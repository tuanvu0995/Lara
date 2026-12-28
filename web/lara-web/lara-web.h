/* lara-web: WebKit behind a socket. platform.c is the WPE platform (a display whose views have no screen, their
 * pictures, the clipboard), views.c the web views and downloads, main.c the socket. */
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
