/* Ladder step 4: starts one of Ladybird's helpers as the hub would, with a socket to talk to, sees that it
 * stays up waiting on it, then closes the socket and reports how the helper ended. It sends no message of the
 * helper's protocol. Usage: helper PROGRAM [ARGUMENT...] */
#define _GNU_SOURCE
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;
enum { HELPER_FD = 3 };

int main(int argc, char **argv)
{
    if (argc < 2) { fputs("usage: helper PROGRAM [ARGUMENT...]\n", stderr); return 2; }
    const char *name = strrchr(argv[1], '/') ? strrchr(argv[1], '/') + 1 : argv[1];
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair)) { perror("helper: socketpair"); return 1; }
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, pair[1], HELPER_FD);
    setenv("INHERITED_HANDLES", "ipc:socket:3", 1);
    pid_t pid;
    int error = posix_spawn(&pid, argv[1], &actions, NULL, argv + 1, environ);
    if (error) { printf("helper: cannot start %s: %s\n", name, strerror(error)); return 1; }
    close(pair[1]);
    sleep(3);
    int status;
    if (waitpid(pid, &status, WNOHANG) == pid) {
        printf("helper: %s ended by itself, %s %d\n", name, WIFSIGNALED(status) ? "signal" : "status",
               WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
        return 1;
    }
    printf("helper: %s is up after 3 s\n", name);
    close(pair[0]);
    for (int i = 0; i < 50; i++) {
        if (waitpid(pid, &status, WNOHANG) == pid) {
            printf("helper: it ended when the socket closed, %s %d\n", WIFSIGNALED(status) ? "signal" : "status",
                   WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
            puts("helper: ok");
            return 0;
        }
        usleep(100000);
    }
    puts("helper: it did not end when the socket closed; killed");
    kill(pid, 9);
    waitpid(pid, &status, 0);
    return 1;
}
