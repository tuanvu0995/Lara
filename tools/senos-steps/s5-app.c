/* Step 5, the program of an app whose libexec/ holds the children:
 *     app.elf gsubprocess              GLib starts a child and passes it one end of a SEQPACKET pair
 *     app.elf helper <WebKit program>  starts WebKit's network or web process with a socket, sees that it stays
 *                                      up, closes the socket and reports how it ended
 * WebKit's protocol is not spoken. */
#include <gio/gio.h>
#include <glib-unix.h>
#include <signal.h>
#include <spawn.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include "common.h"

extern char **environ;
enum { CHILD_FD = 3, UP_SECONDS = 20 };
#define CHILD "/data/apps/step5/libexec/s5-child"

static GMainLoop *loop;

static gboolean message(gint fd, GIOCondition condition, gpointer data)
{
    char buffer[16] = { 0 };
    ssize_t n = recv(fd, buffer, sizeof buffer - 1, 0);
    printf("gsubprocess: received %d bytes \"%s\"%s%s\n", (int)n, buffer, n < 0 ? " error " : "", n < 0 ? strerror(errno) : "");
    g_main_loop_quit(loop);
    return G_SOURCE_REMOVE;
}

static gboolean late(gpointer data)
{
    puts("gsubprocess: FAIL nothing arrived in 30 s");
    exit(1);
}

static int with_gsubprocess(void)
{
    int pair[2];
    g_autoptr(GError) error = NULL;
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) { printf("gsubprocess: FAIL socketpair: %s\n", strerror(errno)); return 1; }
    g_autoptr(GSubprocessLauncher) launcher = g_subprocess_launcher_new(G_SUBPROCESS_FLAGS_INHERIT_FDS);
    g_subprocess_launcher_take_fd(launcher, pair[1], CHILD_FD);
    g_autoptr(GSubprocess) child = g_subprocess_launcher_spawn(launcher, &error, CHILD, NULL);
    if (!child) { printf("gsubprocess: FAIL spawn: %s\n", error->message); return 1; }
    printf("gsubprocess: started pid %s\n", g_subprocess_get_identifier(child));
    g_clear_object(&launcher);
    loop = g_main_loop_new(NULL, FALSE);
    g_unix_fd_add(pair[0], G_IO_IN | G_IO_HUP, message, NULL);
    g_timeout_add_seconds(30, late, NULL);
    g_main_loop_run(loop);
    if (!g_subprocess_wait_check(child, NULL, &error)) { printf("gsubprocess: FAIL wait: %s\n", error->message); return 1; }
    puts("gsubprocess: ok");
    return 0;
}

static int with_helper(char *program)
{
    const char *name = strrchr(program, '/') ? strrchr(program, '/') + 1 : program;
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) { printf("helper: FAIL socketpair: %s\n", strerror(errno)); return 1; }
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, pair[1], CHILD_FD);
    char *arguments[] = { program, "1", "3", NULL };    /* process identifier and descriptor, as WebKit passes them */
    pid_t pid;
    int error = posix_spawn(&pid, program, &actions, NULL, arguments, environ);
    if (error) { printf("helper: FAIL cannot start %s: %s\n", name, strerror(error)); return 1; }
    close(pair[1]);
    printf("helper: %s started, pid %d\n", name, pid);
    int status;
    for (int i = 0; i < UP_SECONDS * 10; i++) {
        pid_t got = waitpid(pid, &status, WNOHANG);
        if (got == pid) {
            printf("helper: FAIL %s ended by itself after %.1f s, %s %d\n", name, i / 10.0, WIFSIGNALED(status) ? "signal" : "status",
                   WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
            return 1;
        }
        if (got < 0) { printf("helper: FAIL waitpid: %s\n", strerror(errno)); return 1; }
        usleep(100000);
    }
    printf("helper: %s is up after %d s\n", name, UP_SECONDS);
    FILE *procs = fopen("/proc/procs", "r");
    if (procs) {
        char line[512];
        while (fgets(line, sizeof line, procs)) if (strstr(line, "step5")) fputs(line, stdout);
        fclose(procs);
    }
    close(pair[0]);
    for (int i = 0; i < 100; i++) {
        if (waitpid(pid, &status, WNOHANG) == pid) {
            printf("helper: it ended when the socket closed, %s %d\nhelper: ok\n", WIFSIGNALED(status) ? "signal" : "status",
                   WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
            return 0;
        }
        usleep(100000);
    }
    puts("helper: it did not end within 10 s of the socket closing; killed");
    kill(pid, SIGKILL);
    waitpid(pid, &status, 0);
    return 1;
}

int main(int argc, char **argv)
{
    set_environment();
    if (argc > 1 && !strcmp(argv[1], "gsubprocess")) return with_gsubprocess();
    if (argc > 2 && !strcmp(argv[1], "helper")) return with_helper(argv[2]);
    puts("usage: app.elf gsubprocess | helper <program>");
    return 2;
}
