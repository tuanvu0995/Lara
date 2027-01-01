/* lara-web: the engine of Lara (docs/browser.md). lara starts it with a socket on descriptor 3; it ends when the
 * socket closes. */
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <glib-unix.h>
#include <signal.h>
#include <spawn.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

#include "lara-web.h"

/* The argument that makes this program check the GPU and end, and how long that may take */
#define GPU_CHECK           "--check-gpu"
#define GPU_CHECK_SECONDS   5

extern char **environ;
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
    if (header.type == LARA_LOGIN_FILL) explicit_bzero(packet, sizeof packet);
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

gboolean lara_uses_gpu(void) { return g_getenv("LARA_GPU_REQUESTED") != NULL; }

/* Switch the environment that later web processes start with to software drawing: softpipe compositing, Skia
 * painting on the CPU, and none of meo-vulkan's libraries. Used when the GPU check fails and when a web process
 * dies while the GPU is in use, so that a failing or hung GPU costs one reload, not every page. */
void lara_use_software_drawing(const char *reason)
{
    if (!lara_uses_gpu()) return;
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

/* The check of the GPU, in a process of its own (`lara-web --check-gpu`): makes a surfaceless EGL context, sees that
 * Zink is behind it, fills a small picture and reads it back. Reading waits for the GPU, so one that takes work and
 * never finishes it is found here and not by the first page. Returns the exit code: 0 when the GPU can draw. */
static int check_gpu(void)
{
    enum {
        EGL_SURFACELESS = 0x31DD, EGL_ES_API = 0x30A0, EGL_CLIENT_VERSION = 0x3098, EGL_END = 0x3038,
        GL_TEX_2D = 0x0DE1, GL_RGBA_FORMAT = 0x1908, GL_BYTES = 0x1401, GL_RENDERER_NAME = 0x1F01,
        GL_FRAME = 0x8D40, GL_COLOR_0 = 0x8CE0, GL_COMPLETE = 0x8CD5, GL_COLOR_BIT = 0x4000, SIDE = 16
    };
    void *egl = dlopen("libEGL.so.1", RTLD_LAZY), *gles = dlopen("libGLESv2.so.2", RTLD_LAZY);
    const char *reason = NULL;
#define NEED(library, result, name, ...) \
    result (*name)(__VA_ARGS__) = library ? (result (*)(__VA_ARGS__))dlsym(library, #name) : NULL; \
    if (!name) reason = "no " #name
    NEED(egl, void *, eglGetPlatformDisplay, unsigned int, void *, const intptr_t *);
    NEED(egl, unsigned int, eglInitialize, void *, int *, int *);
    NEED(egl, unsigned int, eglBindAPI, unsigned int);
    NEED(egl, void *, eglCreateContext, void *, void *, void *, const int *);
    NEED(egl, unsigned int, eglMakeCurrent, void *, void *, void *, void *);
    NEED(gles, const unsigned char *, glGetString, unsigned int);
    NEED(gles, void, glGenTextures, int, unsigned int *);
    NEED(gles, void, glBindTexture, unsigned int, unsigned int);
    NEED(gles, void, glTexImage2D, unsigned int, int, int, int, int, int, unsigned int, unsigned int, const void *);
    NEED(gles, void, glGenFramebuffers, int, unsigned int *);
    NEED(gles, void, glBindFramebuffer, unsigned int, unsigned int);
    NEED(gles, void, glFramebufferTexture2D, unsigned int, unsigned int, unsigned int, unsigned int, int);
    NEED(gles, unsigned int, glCheckFramebufferStatus, unsigned int);
    NEED(gles, void, glClearColor, float, float, float, float);
    NEED(gles, void, glClear, unsigned int);
    NEED(gles, void, glReadPixels, int, int, int, int, unsigned int, unsigned int, void *);
#undef NEED
    if (reason) goto failed;

    const int version[] = { EGL_CLIENT_VERSION, 2, EGL_END };
    void *display = eglGetPlatformDisplay(EGL_SURFACELESS, NULL, NULL), *context = NULL;
    reason = "no EGL context";
    if (!display || !eglInitialize(display, NULL, NULL) || !eglBindAPI(EGL_ES_API)) goto failed;
    context = eglCreateContext(display, NULL, NULL, version);
    if (!context || !eglMakeCurrent(display, NULL, NULL, context)) goto failed;
    const char *renderer = (const char *)glGetString(GL_RENDERER_NAME);
    reason = renderer ? renderer : "no renderer";
    if (!renderer || !strstr(renderer, "zink")) goto failed;

    unsigned int texture = 0, frame = 0;
    glGenTextures(1, &texture);
    glBindTexture(GL_TEX_2D, texture);
    glTexImage2D(GL_TEX_2D, 0, GL_RGBA_FORMAT, SIDE, SIDE, 0, GL_RGBA_FORMAT, GL_BYTES, NULL);
    glGenFramebuffers(1, &frame);
    glBindFramebuffer(GL_FRAME, frame);
    glFramebufferTexture2D(GL_FRAME, GL_COLOR_0, GL_TEX_2D, texture, 0);
    reason = "no frame to draw in";
    if (glCheckFramebufferStatus(GL_FRAME) != GL_COMPLETE) goto failed;
    glClearColor(1, 0, 1, 1);
    glClear(GL_COLOR_BIT);
    unsigned char pixels[SIDE * SIDE * 4] = { 0 };
    static const unsigned char expected[4] = { 255, 0, 255, 255 };
    glReadPixels(0, 0, SIDE, SIDE, GL_RGBA_FORMAT, GL_BYTES, pixels);
    reason = "wrong pixels";
    for (size_t i = 0; i < sizeof pixels; i++)
        if (pixels[i] != expected[i % 4]) goto failed;
    g_printerr("lara-web: GPU renderer ready: %s\n", renderer);
    return 0;

failed:
    g_printerr("lara-web: GPU check: %s\n", reason);
    return 1;
}

/* When the GPU was asked for (LARA_GPU_REQUESTED), checks it before WebKit starts a web process, and goes to software
 * drawing when it fails. The check is a process of its own with a time limit, so a driver that hangs or crashes
 * costs Lara a few seconds and nothing else. One that not even SIGKILL ends is left behind. */
static void check_gpu_or_fall_back(char *program)
{
    if (!lara_uses_gpu()) return;
    char *arguments[] = { program, (char *)GPU_CHECK, NULL };
    pid_t child;
    if (posix_spawn(&child, program, NULL, NULL, arguments, environ)) {
        lara_use_software_drawing("cannot start the GPU check");
        return;
    }
    const gint64 end = g_get_monotonic_time() + GPU_CHECK_SECONDS * G_USEC_PER_SEC;
    int status = 0;
    pid_t ended;
    while ((ended = waitpid(child, &status, WNOHANG)) == 0 || (ended < 0 && errno == EINTR)) {
        if (g_get_monotonic_time() >= end) break;
        g_usleep(10 * 1000);
    }
    if (ended == child) {
        if (!WIFEXITED(status) || WEXITSTATUS(status)) lara_use_software_drawing("the GPU check failed");
        return;
    }
    kill(child, SIGKILL);
    for (int i = 0; i < 50 && waitpid(child, &status, WNOHANG) == 0; i++) g_usleep(10 * 1000);
    lara_use_software_drawing("the GPU did not answer");
}

int main(int argc, char **argv)
{
    g_set_prgname("lara-web");
    if (argc > 1 && !strcmp(argv[1], GPU_CHECK)) return check_gpu();
    /* The socket is this process's alone: a child that kept it would hide from lara that the engine ended */
    fcntl(LARA_SOCKET_FD, F_SETFD, FD_CLOEXEC);
    /* On SenOS an installed app may write only its own data folder, which C3_APPDATA names */
    const char *own = g_getenv("C3_APPDATA");
    g_autofree char *data = own ? g_build_filename(own, "data", NULL) : g_build_filename(g_get_user_data_dir(), "lara", NULL);
    g_autofree char *cache = own ? g_build_filename(own, "cache", NULL) : g_build_filename(g_get_user_cache_dir(), "lara", NULL);
    g_mkdir_with_parents(data, 0700);
    g_mkdir_with_parents(cache, 0700);
    use_library_package(cache);
    scan_without_fork();
    check_gpu_or_fall_back(argv[0]);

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
