/* The WPE platform of lara-web. WebKit draws each frame into a buffer and hands it to render_buffer(); what
 * changed is copied into memory shared with lara. WebKit is told that the frame was shown only when lara says so
 * (LARA_FRAME_DONE), which holds the next one back and keeps lara from reading a picture that is being written. */
#define _GNU_SOURCE
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#include "lara-web.h"

/* ---- toplevel ----
 * WebKit draws a page only while its view is in a window: a view without one is never rendered. Each view gets
 * one of its own, which is always the active one. */

#define LARA_TYPE_TOPLEVEL (lara_toplevel_get_type())
G_DECLARE_FINAL_TYPE(LaraToplevel, lara_toplevel, LARA, TOPLEVEL, WPEToplevel)

struct _LaraToplevel {
    WPEToplevel parent;
};

G_DEFINE_FINAL_TYPE(LaraToplevel, lara_toplevel, WPE_TYPE_TOPLEVEL)

static void lara_toplevel_class_init(LaraToplevelClass *klass) { (void)klass; }

static void lara_toplevel_init(LaraToplevel *toplevel) { (void)toplevel; }

/* ---- view ---- */

#define LARA_TYPE_VIEW (lara_view_get_type())
G_DECLARE_FINAL_TYPE(LaraView, lara_view, LARA, VIEW, WPEView)

struct _LaraView {
    WPEView parent;
    uint32_t id;
    uint8_t *pixels;          /* width * height * 4 bytes shared with lara, NULL before the first size */
    int width, height;
    gboolean fresh;           /* the surface holds nothing yet: the whole frame is copied */
    WPEBuffer *pending;       /* rendered, not yet acknowledged */
};

G_DEFINE_FINAL_TYPE(LaraView, lara_view, WPE_TYPE_VIEW)

static void surface_drop(LaraView *view)
{
    if (view->pixels) munmap(view->pixels, (size_t)view->width * view->height * 4);
    view->pixels = NULL;
    view->width = view->height = 0;
}

static gboolean surface_make(LaraView *view, int width, int height)
{
    surface_drop(view);
    size_t length = (size_t)width * height * 4;
    int fd = memfd_create("lara-surface", MFD_CLOEXEC);
    if (fd < 0 || ftruncate(fd, (off_t)length)) {
        if (fd >= 0) close(fd);
        return FALSE;
    }
    void *pixels = mmap(NULL, length, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (pixels == MAP_FAILED) {
        close(fd);
        return FALSE;
    }
    view->pixels = pixels;
    view->width = width;
    view->height = height;
    view->fresh = TRUE;
    lara_send(LARA_SURFACE, view->id, width, height, 0, 0, NULL, fd);
    close(fd);
    return TRUE;
}

/* Copies one rectangle into the surface and widens `changed` (empty: width 0) to hold it */
static void copy_rect(LaraView *view, const uint8_t *from, size_t stride, const WPERectangle *rect,
                      WPERectangle *changed)
{
    int x = MAX(rect->x, 0), y = MAX(rect->y, 0);
    int right = MIN(rect->x + rect->width, view->width), bottom = MIN(rect->y + rect->height, view->height);
    if (right <= x || bottom <= y) return;
    for (int row = y; row < bottom; row++)
        memcpy(view->pixels + ((size_t)row * view->width + x) * 4, from + (size_t)row * stride + (size_t)x * 4,
               (size_t)(right - x) * 4);
    if (changed->width) {
        right = MAX(right, changed->x + changed->width);
        bottom = MAX(bottom, changed->y + changed->height);
        x = MIN(x, changed->x);
        y = MIN(y, changed->y);
    }
    *changed = (WPERectangle){ x, y, right - x, bottom - y };
}

static gboolean lara_view_render_buffer(WPEView *wpe_view, WPEBuffer *buffer, const WPERectangle *damage,
                                        guint n_damage, GError **error)
{
    LaraView *view = LARA_VIEW(wpe_view);
    int width = wpe_buffer_get_width(buffer), height = wpe_buffer_get_height(buffer);
    GBytes *bytes = wpe_buffer_import_to_pixels(buffer, error); /* owned by the buffer */
    if (!bytes) return FALSE;
    gsize size = 0;
    const uint8_t *from = g_bytes_get_data(bytes, &size);
    size_t stride = WPE_IS_BUFFER_SHM(buffer) ? wpe_buffer_shm_get_stride(WPE_BUFFER_SHM(buffer))
                                              : size / (size_t)MAX(height, 1);
    if (width <= 0 || height <= 0 || stride < (size_t)width * 4 || size < stride * (size_t)(height - 1) + (size_t)width * 4) {
        g_set_error_literal(error, WPE_VIEW_ERROR, WPE_VIEW_ERROR_RENDER_FAILED, "a frame of impossible size");
        return FALSE;
    }
    if ((width != view->width || height != view->height) && !surface_make(view, width, height)) {
        g_set_error_literal(error, WPE_VIEW_ERROR, WPE_VIEW_ERROR_RENDER_FAILED, "no memory for the surface");
        return FALSE;
    }
    g_set_object(&view->pending, buffer);
    WPERectangle changed = { 0, 0, 0, 0 };
    if (view->fresh || !n_damage) {
        const WPERectangle all = { 0, 0, width, height };
        copy_rect(view, from, stride, &all, &changed);
        view->fresh = FALSE;
    } else {
        for (guint i = 0; i < n_damage; i++) copy_rect(view, from, stride, &damage[i], &changed);
    }
    /* one message a frame, also when nothing changed: lara answers each with one LARA_FRAME_DONE */
    lara_send(LARA_FRAME, view->id, changed.x, changed.y, changed.width, changed.height, NULL, -1);
    return TRUE;
}

void lara_view_frame_done(WPEView *wpe_view)
{
    LaraView *view = LARA_VIEW(wpe_view);
    g_autoptr(WPEBuffer) buffer = g_steal_pointer(&view->pending);
    if (!buffer) return;
    wpe_view_buffer_rendered(wpe_view, buffer);
    wpe_view_buffer_released(wpe_view, buffer); /* it was copied: WebKit may draw into it again */
}

void lara_view_resize(WPEView *wpe_view, uint32_t id, int width, int height)
{
    LaraView *view = LARA_VIEW(wpe_view);
    view->id = id;
    width = CLAMP(width, 1, 8192);
    height = CLAMP(height, 1, 8192);
    WPEToplevel *toplevel = wpe_view_get_toplevel(wpe_view);
    if (toplevel) wpe_toplevel_resized(toplevel, width, height);
    wpe_view_resized(wpe_view, width, height);
}

static void lara_view_finalize(GObject *object)
{
    LaraView *view = LARA_VIEW(object);
    surface_drop(view);
    g_clear_object(&view->pending);
    G_OBJECT_CLASS(lara_view_parent_class)->finalize(object);
}

static void lara_view_constructed(GObject *object)
{
    G_OBJECT_CLASS(lara_view_parent_class)->constructed(object);
    WPEView *view = WPE_VIEW(object);
    g_autoptr(WPEToplevel) toplevel = g_object_new(LARA_TYPE_TOPLEVEL, "display", wpe_view_get_display(view), NULL);
    wpe_view_set_toplevel(view, toplevel);
    wpe_toplevel_state_changed(toplevel, WPE_TOPLEVEL_STATE_ACTIVE);
}

static void lara_view_class_init(LaraViewClass *klass)
{
    G_OBJECT_CLASS(klass)->constructed = lara_view_constructed;
    G_OBJECT_CLASS(klass)->finalize = lara_view_finalize;
    WPE_VIEW_CLASS(klass)->render_buffer = lara_view_render_buffer;
}

static void lara_view_init(LaraView *view) { (void)view; }

/* ---- clipboard ---- */

#define LARA_TYPE_PASTEBOARD (lara_pasteboard_get_type())
G_DECLARE_FINAL_TYPE(LaraPasteboard, lara_pasteboard, LARA, PASTEBOARD, WPEClipboard)

struct _LaraPasteboard {
    WPEClipboard parent;
    gboolean from_lara; /* the content being set came from lara: it is not sent back */
};

G_DEFINE_FINAL_TYPE(LaraPasteboard, lara_pasteboard, WPE_TYPE_CLIPBOARD)

static void lara_pasteboard_changed(WPEClipboard *clipboard, GPtrArray *formats, gboolean is_local,
                                   WPEClipboardContent *content)
{
    WPE_CLIPBOARD_CLASS(lara_pasteboard_parent_class)->changed(clipboard, formats, is_local, content);
    if (LARA_PASTEBOARD(clipboard)->from_lara || !content) return;
    const char *text = wpe_clipboard_content_get_text(content);
    if (text) lara_send(LARA_COPIED, 0, 0, 0, 0, 0, text, -1);
}

static void lara_pasteboard_class_init(LaraPasteboardClass *klass)
{
    WPE_CLIPBOARD_CLASS(klass)->changed = lara_pasteboard_changed;
}

static void lara_pasteboard_init(LaraPasteboard *clipboard) { (void)clipboard; }

/* ---- display ---- */

#define LARA_TYPE_DISPLAY (lara_display_get_type())
G_DECLARE_FINAL_TYPE(LaraDisplay, lara_display, LARA, DISPLAY, WPEDisplay)

struct _LaraDisplay {
    WPEDisplay parent;
    WPEKeymap *keymap;
    WPEClipboard *clipboard;
};

G_DEFINE_FINAL_TYPE(LaraDisplay, lara_display, WPE_TYPE_DISPLAY)

static gboolean lara_display_connect(WPEDisplay *display, GError **error)
{
    (void)display;
    (void)error;
    return TRUE;
}

static WPEView *lara_display_create_view(WPEDisplay *display)
{
    return g_object_new(LARA_TYPE_VIEW, "display", display, NULL);
}

static WPEKeymap *lara_display_get_keymap(WPEDisplay *display)
{
    LaraDisplay *self = LARA_DISPLAY(display);
    if (!self->keymap) self->keymap = wpe_keymap_xkb_new();
    return self->keymap;
}

static WPEClipboard *lara_display_get_clipboard(WPEDisplay *display)
{
    LaraDisplay *self = LARA_DISPLAY(display);
    if (!self->clipboard) self->clipboard = g_object_new(LARA_TYPE_PASTEBOARD, "display", display, NULL);
    return self->clipboard;
}

void lara_clipboard_set(WPEDisplay *display, const char *text)
{
    LaraPasteboard *clipboard = LARA_PASTEBOARD(lara_display_get_clipboard(display));
    WPEClipboardContent *content = wpe_clipboard_content_new();
    wpe_clipboard_content_set_text(content, text);
    clipboard->from_lara = TRUE;
    wpe_clipboard_set_content(WPE_CLIPBOARD(clipboard), content);
    clipboard->from_lara = FALSE;
    wpe_clipboard_content_unref(content);
}

static void lara_display_dispose(GObject *object)
{
    LaraDisplay *self = LARA_DISPLAY(object);
    g_clear_object(&self->keymap);
    g_clear_object(&self->clipboard);
    G_OBJECT_CLASS(lara_display_parent_class)->dispose(object);
}

static void lara_display_class_init(LaraDisplayClass *klass)
{
    G_OBJECT_CLASS(klass)->dispose = lara_display_dispose;
    WPEDisplayClass *display = WPE_DISPLAY_CLASS(klass);
    display->connect = lara_display_connect;
    display->create_view = lara_display_create_view;
    display->get_keymap = lara_display_get_keymap;
    display->get_clipboard = lara_display_get_clipboard;
}

static void lara_display_init(LaraDisplay *display) { (void)display; }

WPEDisplay *lara_display_new(void) { return g_object_new(LARA_TYPE_DISPLAY, NULL); }
