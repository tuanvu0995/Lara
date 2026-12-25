/* Ladder steps W2 and W4: starts WPENetworkProcess or WPEWebProcess with a socket to talk to, sees that it
 * stays up waiting on it, then closes the socket and reports how it ended. It sends no message of WebKit's
 * protocol. Usage: wpe-helper PROGRAM
 * The arguments (process identifier, descriptor number) and the socket type are what a trace of WPE 2.54.4 on
 * Linux showed. */
#define _GNU_SOURCE
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;
enum { HELPER_FD = 3 };

int main(int argc, char **argv)
{
    if (argc != 2) { fputs("usage: wpe-helper PROGRAM\n", stderr); return 2; }
    const char *name = strrchr(argv[1], '/') ? strrchr(argv[1], '/') + 1 : argv[1];
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) { perror("wpe-helper: socketpair"); return 1; }
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, pair[1], HELPER_FD);
    char *child_argv[] = { argv[1], "1", "3", NULL };
    pid_t pid;
    int error = posix_spawn(&pid, argv[1], &actions, NULL, child_argv, environ);
    if (error) { printf("wpe-helper: cannot start %s: %s\n", name, strerror(error)); return 1; }
    close(pair[1]);
    sleep(3);
    int status;
    if (waitpid(pid, &status, WNOHANG) == pid) {
        printf("wpe-helper: %s ended by itself, %s %d\n", name, WIFSIGNALED(status) ? "signal" : "status",
               WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
        return 1;
    }
    printf("wpe-helper: %s is up after 3 s\n", name);
    close(pair[0]);
    for (int i = 0; i < 50; i++) {
        if (waitpid(pid, &status, WNOHANG) == pid) {
            printf("wpe-helper: it ended when the socket closed, %s %d\n",
                   WIFSIGNALED(status) ? "signal" : "status",
                   WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
            puts("wpe-helper: ok");
            return 0;
        }
        usleep(100000);
    }
    puts("wpe-helper: it did not end when the socket closed; killed");
    kill(pid, SIGKILL);
    waitpid(pid, &status, 0);
    return 1;
}
