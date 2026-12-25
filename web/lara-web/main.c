/* lara-web: the engine of Lara (docs/browser.md). lara starts it with a socket on descriptor 3; it ends when the
 * socket closes. */
#include <errno.h>
#include <glib-unix.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/uio.h>

#include "lara-web.h"

static GMainLoop *loop;

void lara_send(uint32_t type, uint32_t view, int a, int b, int c, int d, const char *text, int fd)
{
    struct lara_header header = { type, view, { a, b, c, d } };
    size_t length = text ? strlen(text) : 0;
    if (length > LARA_TEXT_MAX) length = LARA_TEXT_MAX;
    struct iovec parts[2] = { { &header, sizeof header }, { (void *)text, length } };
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

int main(void)
{
    g_set_prgname("lara-web");
    scan_without_fork();
    /* On SenOS an installed app may write only its own data folder, which C3_APPDATA names */
    const char *own = g_getenv("C3_APPDATA");
    g_autofree char *data = own ? g_build_filename(own, "data", NULL) : g_build_filename(g_get_user_data_dir(), "lara", NULL);
    g_autofree char *cache = own ? g_build_filename(own, "cache", NULL) : g_build_filename(g_get_user_cache_dir(), "lara", NULL);
    g_mkdir_with_parents(data, 0700);
    g_mkdir_with_parents(cache, 0700);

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
