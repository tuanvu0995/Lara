/* lara-web: the engine of Lara (docs/browser.md). lara starts it with a socket on descriptor 3; it ends when the
 * socket closes. */
#include <dlfcn.h>
#include <errno.h>
#include <glib-unix.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>

#include "lara-web.h"

static GMainLoop *loop;

void lara_send(uint32_t type, uint32_t view, int a, int b, int c, int d, const char *text, int fd)
{
    lara_send_bytes(type, view, a, b, c, d, text, text ? strlen(text) : 0, fd);
}

void lara_send_bytes(uint32_t type, uint32_t view, int a, int b, int c, int d, const void *bytes, size_t length,
                     int fd)
{
    struct lara_header header = { type, view, { a, b, c, d } };
    if (length > LARA_TEXT_MAX) length = LARA_TEXT_MAX;
    struct iovec parts[2] = { { &header, sizeof header }, { (void *)bytes, length } };
    union {
        struct cmsghdr header;
        char bytes[CMSG_SPACE(sizeof(int))];
    } control = { 0 };
    struct msghdr message = { .msg_iov = parts, .msg_iovlen = 2 };
    if (fd >= 0) {
        message.msg_control = control.bytes;
        message.msg_controllen = sizeof control.bytes;
        struct cmsghdr *rights = CMSG_FIRSTHDR(&message);
        rights->cmsg_level = SOL_SOCKET;
        rights->cmsg_type = SCM_RIGHTS;
        rights->cmsg_len = CMSG_LEN(sizeof fd);
        memcpy(CMSG_DATA(rights), &fd, sizeof fd);
    }
    /* lara reads all the time, so a full socket empties: wait for it. A closed one ends the loop. */
    while (sendmsg(LARA_SOCKET_FD, &message, MSG_NOSIGNAL) < 0)
        if (errno != EINTR) {
            if (loop) g_main_loop_quit(loop);
            return;
        }
}

static gboolean on_socket(gint fd, GIOCondition condition, gpointer data)
{
    static char packet[LARA_MESSAGE_MAX + 1];
    (void)data;
    ssize_t length = recv(fd, packet, LARA_MESSAGE_MAX, MSG_DONTWAIT);
    if (length < 0 && (errno == EAGAIN || errno == EINTR) && !(condition & G_IO_HUP)) return G_SOURCE_CONTINUE;
    if (length < (ssize_t)sizeof(struct lara_header)) {
        g_main_loop_quit(loop);
        return G_SOURCE_REMOVE;
    }
    struct lara_header header;
    memcpy(&header, packet, sizeof header);
    packet[length] = '\0';
    lara_views_handle(&header, packet + sizeof header);
    return G_SOURCE_CONTINUE;
}

/* GStreamer looks through its plugins in a helper process that it forks. SenOS has no fork, so without a registry
 * built beforehand the looking is done in the process itself (untested; docs/browser.md). WebKit's processes
 * inherit this. */
static void scan_without_fork(void)
{
    const char *registry = g_getenv("GST_REGISTRY");
    if (!registry || !g_file_test(registry, G_FILE_TEST_EXISTS)) g_setenv("GST_REGISTRY_FORK", "no", FALSE);
}

/* On MeoOS the engine is the library package `webkit` in /data/apps/webkit. The libraries it took from Debian look
 * for their files below /usr and /etc; these name the package's copies instead. The caller has set LD_LIBRARY_PATH
 * (read by the loader before this runs). WebKit's processes inherit all of it. */
#define LIBRARY "/data/apps/webkit"
static void use_library_package(const char *cache)
{
    if (!g_file_test(LIBRARY "/libexec", G_FILE_TEST_IS_DIR)) return;
    static const char *const names[][2] = {
        { "GIO_MODULE_DIR", LIBRARY "/lib/gio/modules" },            /* TLS (glib-networking), proxies */
        { "GSETTINGS_SCHEMA_DIR", LIBRARY "/share/glib-2.0/schemas" },
        { "FONTCONFIG_FILE", LIBRARY "/etc/fonts/fonts.conf" },
        /* where fonts.conf's relative includes (conf.d) are looked for; without it fontconfig looks in /etc/fonts,
         * which MeoOS does not have: no font aliases and no ascent or descent, and large text is cut at the top */
        { "FONTCONFIG_PATH", LIBRARY "/etc/fonts" },
        { "XKB_CONFIG_ROOT", LIBRARY "/share/xkeyboard-config-2" },
        { "GST_PLUGIN_SYSTEM_PATH", LIBRARY "/lib/gstreamer-1.0" },
        /* FFmpeg's decoders, when the user has downloaded them; GStreamer works without the folder */
        { "GST_PLUGIN_PATH", "/data/codecs/ffmpeg63/lib" },
        { "__EGL_VENDOR_LIBRARY_DIRS", LIBRARY "/share/glvnd/egl_vendor.d" },
        { "LIBGL_DRIVERS_PATH", LIBRARY "/lib/dri" },
        { "GBM_BACKENDS_PATH", LIBRARY "/lib/gbm" },
        /* ORC makes code at run time, and MeoOS gives no memory that is writable and executable: its C versions */
        { "ORC_CODE", "backup" },
        /* settings kept in memory: dconf would write outside the app's folder */
        { "GSETTINGS_BACKEND", "memory" },
        /* share/mime: types of file names (the video controls' icons are found by theirs) */
        { "XDG_DATA_DIRS", LIBRARY "/share" },
#ifdef LARA_GST_DEBUG
        { "GST_DEBUG", LARA_GST_DEBUG },
#endif
    };
    for (gsize i = 0; i < G_N_ELEMENTS(names); i++) g_setenv(names[i][0], names[i][1], FALSE);
    /* GStreamer's list of plugins: rebuilt when a plugin folder changes (the codec download) */
    g_autofree char *registry = g_build_filename(cache, "gstreamer-registry.bin", NULL);
    g_setenv("GST_REGISTRY", registry, FALSE);
    g_setenv("XDG_CACHE_HOME", cache, FALSE); /* fontconfig's cache */
    /* where a video being played is buffered on disk; WebKit's own choice, /var/tmp, an app may not write */
    g_autofree char *media = g_build_filename(cache, "media", NULL);
    g_mkdir_with_parents(media, 0700);
    g_setenv("WPE_SHELL_MEDIA_DISK_CACHE_PATH", media, FALSE);
}

/* When GPU rendering was requested (LARA_GPU_REQUESTED=1), verify surfaceless EGL + Zink before WebKit spawns
 * WPEWebProcess. Any failure (missing device/permission, Vulkan driver failure, or silent fallback to softpipe)
 * switches the inherited environment back to softpipe + CPU Skia so a page never comes up blank. */
/* Switch the environment that later web processes start with to software drawing: softpipe compositing, Skia
 * painting on the CPU, and none of meo-vulkan's libraries. Used when the Zink probe fails and when a web process
 * dies while the GPU is in use, so that a failing or hung GPU costs one reload, not every page. */
void lara_use_software_drawing(const char *reason)
{
    if (!g_getenv("LARA_GPU_REQUESTED")) return;
    g_printerr("lara-web: %s; falling back to softpipe + CPU painting\n", reason);
    unsetenv("MESA_LOADER_DRIVER_OVERRIDE");
    unsetenv("VK_DRIVER_FILES");
    unsetenv("LD_PRELOAD");
    unsetenv("LARA_GPU_REQUESTED");
    setenv("GALLIUM_DRIVER", "softpipe", 1);
    setenv("WEBKIT_SKIA_ENABLE_CPU_RENDERING", "1", 1);
    /* The web process must not load meo-vulkan's libraries either: drop that folder from the path list */
    const char *path = g_getenv("LD_LIBRARY_PATH");
    if (path) {
        g_auto(GStrv) parts = g_strsplit(path, ":", -1);
        g_autoptr(GString) kept = g_string_new(NULL);
        for (char **part = parts; *part; part++) {
            if (!**part || g_str_has_prefix(*part, "/data/apps/meo-vulkan/")) continue;
            if (kept->len) g_string_append_c(kept, ':');
            g_string_append(kept, *part);
        }
        setenv("LD_LIBRARY_PATH", kept->str, 1);
    }
}

static void probe_zink_or_fallback(void)
{
    if (!g_getenv("LARA_GPU_REQUESTED")) return;

    const char *reason = NULL;
    void *egl = dlopen("libEGL.so.1", RTLD_LAZY);
    void *gles = dlopen("libGLESv2.so.2", RTLD_LAZY);
    typedef void *(*get_platform_display_fn)(unsigned int, void *, const intptr_t *);
    typedef unsigned int (*init_fn)(void *, int *, int *);
    typedef unsigned int (*bind_api_fn)(unsigned int);
    typedef void *(*create_ctx_fn)(void *, void *, void *, const int *);
    typedef unsigned int (*make_current_fn)(void *, void *, void *, void *);
    typedef unsigned int (*destroy_ctx_fn)(void *, void *);
    typedef unsigned int (*terminate_fn)(void *);
    typedef const unsigned char *(*get_string_fn)(unsigned int);

    void *display = NULL, *ctx = NULL;
    get_platform_display_fn p_get_disp = egl ? (get_platform_display_fn)dlsym(egl, "eglGetPlatformDisplay") : NULL;
    init_fn p_init = egl ? (init_fn)dlsym(egl, "eglInitialize") : NULL;
    bind_api_fn p_bind = egl ? (bind_api_fn)dlsym(egl, "eglBindAPI") : NULL;
    create_ctx_fn p_create = egl ? (create_ctx_fn)dlsym(egl, "eglCreateContext") : NULL;
    make_current_fn p_current = egl ? (make_current_fn)dlsym(egl, "eglMakeCurrent") : NULL;
    destroy_ctx_fn p_destroy = egl ? (destroy_ctx_fn)dlsym(egl, "eglDestroyContext") : NULL;
    terminate_fn p_term = egl ? (terminate_fn)dlsym(egl, "eglTerminate") : NULL;
    get_string_fn p_str = gles ? (get_string_fn)dlsym(gles, "glGetString") : NULL;

    if (!p_get_disp || !p_init || !p_bind || !p_create || !p_current || !p_destroy || !p_term || !p_str) {
        reason = "missing EGL/GLES2 symbols";
        goto done;
    }
    /* EGL_PLATFORM_SURFACELESS_MESA = 0x31DD, EGL_OPENGL_ES_API = 0x30A0,
     * EGL_CONTEXT_CLIENT_VERSION = 0x3098, EGL_NONE = 0x3038, GL_RENDERER = 0x1F01 */
    display = p_get_disp(0x31DD, NULL, NULL);
    if (!display) { reason = "eglGetPlatformDisplay failed"; goto done; }
    if (!p_init(display, NULL, NULL)) { reason = "eglInitialize failed"; display = NULL; goto done; }
    if (!p_bind(0x30A0)) { reason = "eglBindAPI failed"; goto done; }
    const int attrs[] = { 0x3098, 2, 0x3038 };
    ctx = p_create(display, NULL, NULL, attrs);
    if (!ctx) { reason = "eglCreateContext failed"; goto done; }
    if (!p_current(display, NULL, NULL, ctx)) { reason = "eglMakeCurrent failed"; goto done; }
    const char *renderer = (const char *)p_str(0x1F01);
    if (!renderer || !strstr(renderer, "zink")) {
        reason = renderer ? renderer : "GL_RENDERER is null";
        goto done;
    }
    g_printerr("lara-web: GPU renderer ready: %s\n", renderer);

done:
    if (display && p_current) p_current(display, NULL, NULL, NULL);
    if (display && ctx && p_destroy) p_destroy(display, ctx);
    if (display && p_term) p_term(display);
    if (gles) dlclose(gles);
    if (egl) dlclose(egl);

    if (reason) {
        g_autofree char *why = g_strdup_printf("Zink unavailable (%s)", reason);
        lara_use_software_drawing(why);
    }
}

int main(void)
{
    g_set_prgname("lara-web");
    /* On SenOS an installed app may write only its own data folder, which C3_APPDATA names */
    const char *own = g_getenv("C3_APPDATA");
    g_autofree char *data = own ? g_build_filename(own, "data", NULL) : g_build_filename(g_get_user_data_dir(), "lara", NULL);
    g_autofree char *cache = own ? g_build_filename(own, "cache", NULL) : g_build_filename(g_get_user_cache_dir(), "lara", NULL);
    g_mkdir_with_parents(data, 0700);
    g_mkdir_with_parents(cache, 0700);
    use_library_package(cache);
    scan_without_fork();
    probe_zink_or_fallback();

    g_autoptr(WPEDisplay) display = lara_display_new();
    g_autoptr(GError) error = NULL;
    if (!wpe_display_connect(display, &error)) {
        g_printerr("lara-web: %s\n", error->message);
        return 1;
    }
    wpe_display_set_primary(display);
    g_debug("display ready, data in %s", data); /* shown with G_MESSAGES_DEBUG=all */
    lara_views_init(display, data, cache);
    g_debug("web session ready");

    loop = g_main_loop_new(NULL, FALSE);
    g_unix_fd_add(LARA_SOCKET_FD, G_IO_IN | G_IO_HUP, on_socket, NULL);
    lara_send(LARA_HELLO, 0, LARA_PROTOCOL, 0, 0, 0, NULL, -1);
    g_main_loop_run(loop);
    g_main_loop_unref(loop);
    return 0;
}
