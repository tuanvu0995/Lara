/* Step 1: GLib alone: a thread pool, a main loop and a GSocket on a socket pair. No child process. */
#include <gio/gio.h>
#include <sys/socket.h>
#include "common.h"

static GMainLoop *loop;
static int done;

static void work(gpointer data, gpointer user_data) { g_atomic_int_inc(&done); }

static gboolean readable(GSocket *socket, GIOCondition condition, gpointer data)
{
    char buffer[16] = { 0 };
    g_autoptr(GError) error = NULL;
    gssize n = g_socket_receive(socket, buffer, sizeof buffer - 1, NULL, &error);
    printf("s1: the socket delivered %d bytes \"%s\"%s%s\n", (int)n, buffer, error ? " error " : "",
           error ? error->message : "");
    g_main_loop_quit(loop);
    return G_SOURCE_REMOVE;
}

static gboolean late(gpointer data)
{
    puts("s1: FAIL nothing arrived in 20 s");
    exit(1);
}

int main(void)
{
    set_environment();
    puts("s1: start");
    g_autoptr(GError) error = NULL;
    GThreadPool *pool = g_thread_pool_new(work, NULL, 8, TRUE, &error);
    if (!pool) { printf("s1: FAIL thread pool: %s\n", error->message); return 1; }
    for (int i = 0; i < 100; i++) g_thread_pool_push(pool, GINT_TO_POINTER(i + 1), NULL);
    g_thread_pool_free(pool, FALSE, TRUE);
    printf("s1: thread pool ran %d of 100\n", done);

    int pair[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) { printf("s1: FAIL socketpair: %s\n", strerror(errno)); return 1; }
    GSocket *a = g_socket_new_from_fd(pair[0], &error);
    if (!a) { printf("s1: FAIL g_socket_new_from_fd: %s\n", error->message); return 1; }
    GSocket *b = g_socket_new_from_fd(pair[1], &error);
    if (!b) { printf("s1: FAIL g_socket_new_from_fd: %s\n", error->message); return 1; }
    loop = g_main_loop_new(NULL, FALSE);
    GSource *source = g_socket_create_source(a, G_IO_IN, NULL);
    g_source_set_callback(source, (GSourceFunc)readable, NULL, NULL);
    g_source_attach(source, NULL);
    g_timeout_add_seconds(20, late, NULL);
    if (g_socket_send(b, "hello", 5, NULL, &error) != 5) { printf("s1: FAIL send: %s\n", error ? error->message : "short"); return 1; }
    g_main_loop_run(loop);
    print_memory();
    puts(done == 100 ? "s1: ok" : "s1: FAIL");
    return 0;
}
