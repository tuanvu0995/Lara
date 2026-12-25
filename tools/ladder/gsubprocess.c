/* Ladder step W1: starts a child with GSubprocess, passing it one end of a socket pair, as WebKit starts its
 * processes, and waits for its message in a GLib main loop. */
#include <gio/gio.h>
#include <glib-unix.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

enum { CHILD_FD = 3 };

static gboolean on_message(gint fd, GIOCondition condition, gpointer loop)
{
    char buffer[64] = { 0 };
    (void)condition;
    if (recv(fd, buffer, sizeof buffer - 1, 0) > 0)
        g_print("gsubprocess: the child says \"%s\"\n", buffer);
    g_main_loop_quit(loop);
    return G_SOURCE_REMOVE;
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child"))
        return send(CHILD_FD, "hello", 5, 0) == 5 ? 0 : 1;

    int pair[2];
    g_autoptr(GError) error = NULL;
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) {
        g_print("gsubprocess: cannot create a socket pair\n");
        return 1;
    }
    g_autoptr(GSubprocessLauncher) launcher = g_subprocess_launcher_new(G_SUBPROCESS_FLAGS_INHERIT_FDS);
    g_subprocess_launcher_take_fd(launcher, pair[1], CHILD_FD);
    g_autoptr(GSubprocess) child = g_subprocess_launcher_spawn(launcher, &error, argv[0], "child", NULL);
    if (!child) {
        g_print("gsubprocess: %s\n", error->message);
        return 1;
    }
    g_clear_object(&launcher); /* closes this process's copy of the child's end */
    g_autoptr(GMainLoop) loop = g_main_loop_new(NULL, FALSE);
    g_unix_fd_add(pair[0], G_IO_IN | G_IO_HUP, on_message, loop);
    g_main_loop_run(loop);
    if (!g_subprocess_wait_check(child, NULL, &error)) {
        g_print("gsubprocess: %s\n", error->message);
        return 1;
    }
    g_print("gsubprocess: ok\n");
    return 0;
}
