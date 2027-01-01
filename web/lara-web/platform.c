/* The WPE platform of lara-web. WebKit draws each frame into a buffer and hands it to render_buffer(); what
 * changed is copied into memory shared with lara. Once it is copied WebKit may draw the next frame, while lara still
 * takes this one over. That next frame waits here until lara answers (LARA_FRAME_DONE), which keeps lara from reading
 * a picture that is being written and holds WebKit to one frame ahead. */
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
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

static WPEScreen *lara_toplevel_get_screen(WPEToplevel *toplevel)
{
    WPEDisplay *display = wpe_toplevel_get_display(toplevel);
    return display && wpe_display_get_n_screens(display) ? wpe_display_get_screen(display, 0) : NULL;
}

static void lara_toplevel_class_init(LaraToplevelClass *klass)
{
    WPE_TOPLEVEL_CLASS(klass)->get_screen = lara_toplevel_get_screen;
}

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
    gboolean unanswered;      /* lara has not answered the last LARA_FRAME: the surface is not to be written */
    WPEBuffer *waiting;       /* rendered meanwhile, copied at the answer; NULL: none */
    WPERectangle *damage;     /* what changed in `waiting`: n_damage rectangles, none: everything */
    guint n_damage;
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

#ifdef LARA_FRAME_LOG
/* For measuring only (-DLARA_FRAME_LOG): one line a second of drawing in <app data>/cache/frames.txt. Mean and longest
 * times in us: `gap` between two frames sent to lara, `engine` from WebKit's leave to draw to its next frame (layout,
 * drawing, reading back), `wait` of a finished frame for lara's answer, `copy`, `answer` from LARA_FRAME to it. */
enum { GAP, ENGINE, WAIT, COPY, ANSWER, TIMES };
static struct { gint64 sum, max; int n; } times[TIMES];
static gint64 log_start, last_sent, last_leave, last_ready;
static int late;

static void time_add(int kind, gint64 from, gint64 to)
{
    if (!from || to - from > 200000) return; /* a page at rest */
    times[kind].sum += to - from;
    times[kind].max = MAX(times[kind].max, to - from);
    times[kind].n++;
    late += kind == GAP && to - from > 25000;
}

static void frame_log(gint64 now)
{
    if (!log_start) log_start = now;
    if (now - log_start < 1000000) return;
    static const char *const names[TIMES] = { "gap", "engine", "wait", "copy", "answer" };
    const char *own = g_getenv("C3_APPDATA");
    g_autofree char *path = g_build_filename(own ? own : "/tmp", own ? "cache/frames.txt" : "frames.txt", NULL);
    FILE *file = fopen(path, "a");
    if (file) {
        fprintf(file, "%.1f n %d late %d", now / 1e6, times[GAP].n, late);
        for (int i = 0; i < TIMES; i++)
            fprintf(file, " %s %d max %d", names[i], (int)(times[i].sum / MAX(times[i].n, 1)), (int)times[i].max);
        fputc('\n', file);
        fclose(file);
    }
    memset(times, 0, sizeof(times));
    late = 0;
    log_start = now;
}
#endif

/* Copies what changed into the surface, announces it to lara and lets WebKit draw the next frame */
static gboolean show_buffer(LaraView *view, WPEBuffer *buffer, const WPERectangle *damage, guint n_damage,
                            GError **error)
{
#ifdef LARA_FRAME_LOG
    gint64 begin = g_get_monotonic_time();
    time_add(WAIT, last_ready, begin);
#endif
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
    WPERectangle changed = { 0, 0, 0, 0 };
    if (view->fresh || !n_damage) {
        const WPERectangle all = { 0, 0, width, height };
        copy_rect(view, from, stride, &all, &changed);
        view->fresh = FALSE;
    } else {
        for (guint i = 0; i < n_damage; i++) copy_rect(view, from, stride, &damage[i], &changed);
    }
    view->unanswered = TRUE;
    /* one message a frame, also when nothing changed: lara answers each with one LARA_FRAME_DONE */
    lara_send(LARA_FRAME, view->id, changed.x, changed.y, changed.width, changed.height, NULL, -1);
#ifdef LARA_FRAME_LOG
    gint64 end = g_get_monotonic_time();
    time_add(COPY, begin, end);
    time_add(GAP, last_sent, end);
    last_sent = last_leave = end;
    frame_log(end);
#endif
    wpe_view_buffer_rendered(WPE_VIEW(view), buffer);
    wpe_view_buffer_released(WPE_VIEW(view), buffer); /* it was copied: WebKit may draw into it again */
    return TRUE;
}

static void waiting_drop(LaraView *view)
{
    g_clear_object(&view->waiting);
    g_clear_pointer(&view->damage, g_free);
    view->n_damage = 0;
}

static gboolean lara_view_render_buffer(WPEView *wpe_view, WPEBuffer *buffer, const WPERectangle *damage,
                                        guint n_damage, GError **error)
{
    LaraView *view = LARA_VIEW(wpe_view);
#ifdef LARA_FRAME_LOG
    last_ready = g_get_monotonic_time();
    time_add(ENGINE, last_leave, last_ready);
#endif
    if (!view->unanswered) return show_buffer(view, buffer, damage, n_damage, error);
    if (view->waiting) { /* from a web process that ended: what changed since is not known */
        waiting_drop(view);
        view->fresh = TRUE;
    }
    view->waiting = g_object_ref(buffer);
    view->damage = n_damage ? g_memdup2(damage, n_damage * sizeof(*damage)) : NULL;
    view->n_damage = n_damage;
    return TRUE;
}

void lara_view_frame_done(WPEView *wpe_view)
{
    LaraView *view = LARA_VIEW(wpe_view);
#ifdef LARA_FRAME_LOG
    if (view->unanswered) time_add(ANSWER, last_sent, g_get_monotonic_time());
#endif
    view->unanswered = FALSE;
    if (!view->waiting) return;
    g_autoptr(WPEBuffer) buffer = g_steal_pointer(&view->waiting);
    g_autofree WPERectangle *damage = g_steal_pointer(&view->damage);
    guint n_damage = view->n_damage;
    view->n_damage = 0;
    g_autoptr(GError) error = NULL;
    if (show_buffer(view, buffer, damage, n_damage, &error)) return;
    g_warning("a frame was not shown: %s", error->message);
    view->fresh = TRUE; /* its changes are missing in the surface */
    wpe_view_buffer_rendered(wpe_view, buffer);
    wpe_view_buffer_released(wpe_view, buffer);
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

static void lara_view_set_cursor(WPEView *wpe_view, const char *name)
{
    lara_send(LARA_CURSOR, LARA_VIEW(wpe_view)->id, 0, 0, 0, 0, name ? name : "", -1);
}

static void lara_view_finalize(GObject *object)
{
    LaraView *view = LARA_VIEW(object);
    surface_drop(view);
    waiting_drop(view);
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
    WPE_VIEW_CLASS(klass)->set_cursor_from_name = lara_view_set_cursor;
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

/* ---- screen ----
 * Its clock starts WebKit's frames. Without a screen WebKit counts 16 ms and its own work, which drifts against the
 * 16.667 ms in which lara takes frames (FRAME_GAP). The times here are absolute, so an error does not add up. */

#define FRAME_NS 16666667
#define NS_PER_S 1000000000

#define LARA_TYPE_CLOCK (lara_clock_get_type())
G_DECLARE_FINAL_TYPE(LaraClock, lara_clock, LARA, CLOCK, WPEScreenSyncObserver)

struct _LaraClock {
    WPEScreenSyncObserver parent;
    GMutex lock; /* for what follows */
    GCond changed;
    GThread *thread; /* from the first start until dispose; it waits while the clock is stopped */
    gboolean active, quit;
};

G_DEFINE_FINAL_TYPE(LaraClock, lara_clock, WPE_TYPE_SCREEN_SYNC_OBSERVER)

static gint64 now_ns(void)
{
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (gint64)now.tv_sec * NS_PER_S + now.tv_nsec;
}

static gpointer clock_run(gpointer data)
{
    LaraClock *clock = data;
    gint64 next = 0;
    for (;;) {
        g_mutex_lock(&clock->lock);
        while (!clock->active && !clock->quit) g_cond_wait(&clock->changed, &clock->lock);
        gboolean quit = clock->quit;
        g_mutex_unlock(&clock->lock);
        if (quit) return NULL;
        gint64 now = now_ns();
        next += FRAME_NS;
        if (next <= now) next += ((now - next) / FRAME_NS + 1) * FRAME_NS; /* missed ones are left out */
        struct timespec at = { next / NS_PER_S, next % NS_PER_S };
        while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &at, NULL) == EINTR) {}
        g_mutex_lock(&clock->lock);
        gboolean active = clock->active;
        g_mutex_unlock(&clock->lock);
        if (active) WPE_SCREEN_SYNC_OBSERVER_GET_CLASS(clock)->sync(WPE_SCREEN_SYNC_OBSERVER(clock));
    }
}

static void lara_clock_start(WPEScreenSyncObserver *observer)
{
    LaraClock *clock = LARA_CLOCK(observer);
    g_mutex_lock(&clock->lock);
    clock->active = TRUE;
    if (!clock->thread) clock->thread = g_thread_new("lara-clock", clock_run, clock);
    g_cond_signal(&clock->changed);
    g_mutex_unlock(&clock->lock);
}

static void lara_clock_stop(WPEScreenSyncObserver *observer)
{
    LaraClock *clock = LARA_CLOCK(observer);
    g_mutex_lock(&clock->lock);
    clock->active = FALSE;
    g_mutex_unlock(&clock->lock);
}

static void lara_clock_dispose(GObject *object)
{
    LaraClock *clock = LARA_CLOCK(object);
    g_mutex_lock(&clock->lock);
    clock->quit = TRUE;
    clock->active = FALSE;
    GThread *thread = g_steal_pointer(&clock->thread);
    g_cond_signal(&clock->changed);
    g_mutex_unlock(&clock->lock);
    if (thread) g_thread_join(thread);
    G_OBJECT_CLASS(lara_clock_parent_class)->dispose(object);
}

static void lara_clock_finalize(GObject *object)
{
    g_mutex_clear(&LARA_CLOCK(object)->lock);
    g_cond_clear(&LARA_CLOCK(object)->changed);
    G_OBJECT_CLASS(lara_clock_parent_class)->finalize(object);
}

static void lara_clock_class_init(LaraClockClass *klass)
{
    G_OBJECT_CLASS(klass)->dispose = lara_clock_dispose;
    G_OBJECT_CLASS(klass)->finalize = lara_clock_finalize;
    WPE_SCREEN_SYNC_OBSERVER_CLASS(klass)->start = lara_clock_start;
    WPE_SCREEN_SYNC_OBSERVER_CLASS(klass)->stop = lara_clock_stop;
}

static void lara_clock_init(LaraClock *clock)
{
    g_mutex_init(&clock->lock);
    g_cond_init(&clock->changed);
}

#define LARA_TYPE_SCREEN (lara_screen_get_type())
G_DECLARE_FINAL_TYPE(LaraScreen, lara_screen, LARA, SCREEN, WPEScreen)

struct _LaraScreen {
    WPEScreen parent;
    WPEScreenSyncObserver *clock;
};

G_DEFINE_FINAL_TYPE(LaraScreen, lara_screen, WPE_TYPE_SCREEN)

static void lara_screen_invalidate(WPEScreen *screen) { g_clear_object(&LARA_SCREEN(screen)->clock); }

static WPEScreenSyncObserver *lara_screen_get_sync_observer(WPEScreen *screen)
{
    LaraScreen *self = LARA_SCREEN(screen);
    if (!self->clock) self->clock = g_object_new(LARA_TYPE_CLOCK, NULL);
    return self->clock;
}

static void lara_screen_dispose(GObject *object)
{
    lara_screen_invalidate(WPE_SCREEN(object));
    G_OBJECT_CLASS(lara_screen_parent_class)->dispose(object);
}

static void lara_screen_class_init(LaraScreenClass *klass)
{
    G_OBJECT_CLASS(klass)->dispose = lara_screen_dispose;
    WPE_SCREEN_CLASS(klass)->invalidate = lara_screen_invalidate;
    WPE_SCREEN_CLASS(klass)->get_sync_observer = lara_screen_get_sync_observer;
}

static void lara_screen_init(LaraScreen *screen) { (void)screen; }

/* The screen of LARA_SCREEN ("<width>x<height>", from lara), or NULL without a sensible one: WebKit then uses its own
 * timer. Pages see the size. The physical size makes 96 dots an inch, what WebKit takes without a screen. */
static WPEScreen *screen_new(void)
{
    const char *size = g_getenv("LARA_SCREEN");
    int width, height;
    if (!size || sscanf(size, "%dx%d", &width, &height) != 2 || width < 1 || height < 1 || width > 16384 ||
        height > 16384)
        return NULL;
    WPEScreen *screen = g_object_new(LARA_TYPE_SCREEN, "id", 1u, NULL);
    wpe_screen_set_position(screen, 0, 0);
    wpe_screen_set_size(screen, width, height);
    wpe_screen_set_physical_size(screen, (width * 254 + 480) / 960, (height * 254 + 480) / 960);
    wpe_screen_set_scale(screen, 1);
    wpe_screen_set_refresh_rate(screen, 60000);
    return screen;
}

/* ---- display ---- */

#define LARA_TYPE_DISPLAY (lara_display_get_type())
G_DECLARE_FINAL_TYPE(LaraDisplay, lara_display, LARA, DISPLAY, WPEDisplay)

struct _LaraDisplay {
    WPEDisplay parent;
    WPEKeymap *keymap;
    WPEClipboard *clipboard;
    WPEScreen *screen; /* NULL: none is known */
};

G_DEFINE_FINAL_TYPE(LaraDisplay, lara_display, WPE_TYPE_DISPLAY)

static gboolean lara_display_connect(WPEDisplay *display, GError **error)
{
    (void)error;
    LaraDisplay *self = LARA_DISPLAY(display);
    if (!self->screen) self->screen = screen_new();
    return TRUE;
}

static guint lara_display_get_n_screens(WPEDisplay *display) { return LARA_DISPLAY(display)->screen ? 1 : 0; }

static WPEScreen *lara_display_get_screen(WPEDisplay *display, guint index)
{
    return index ? NULL : LARA_DISPLAY(display)->screen;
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
    g_clear_object(&self->screen);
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
    display->get_n_screens = lara_display_get_n_screens;
    display->get_screen = lara_display_get_screen;
}

static void lara_display_init(LaraDisplay *display) { (void)display; }

WPEDisplay *lara_display_new(void) { return g_object_new(LARA_TYPE_DISPLAY, NULL); }
