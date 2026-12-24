/* Ladder step 3: starts a helper with one end of a socket pair, as Ladybird's hub does, then hands it shared
 * memory over that socket (SCM_RIGHTS). The helper waits with epoll, writes into the memory and answers. */
#define _GNU_SOURCE
#include <fcntl.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;
enum { SIZE = 1 << 20, HELPER_FD = 3 };

#define CHECK(ok, what) do { if (!(ok)) { perror("handover: " what); exit(1); } } while (0)

static int helper(void)
{
    int poller = epoll_create1(EPOLL_CLOEXEC);
    struct epoll_event event = { .events = EPOLLIN };
    CHECK(poller >= 0 && !epoll_ctl(poller, EPOLL_CTL_ADD, HELPER_FD, &event), "epoll");
    CHECK(epoll_wait(poller, &event, 1, 5000) == 1, "epoll_wait");

    char byte, control[CMSG_SPACE(sizeof(int))];
    struct iovec part = { &byte, 1 };
    struct msghdr message = { .msg_iov = &part, .msg_iovlen = 1, .msg_control = control, .msg_controllen = sizeof control };
    CHECK(recvmsg(HELPER_FD, &message, MSG_CMSG_CLOEXEC) == 1, "recvmsg");
    struct cmsghdr *header = CMSG_FIRSTHDR(&message);
    CHECK(header && header->cmsg_type == SCM_RIGHTS, "no descriptor arrived");
    int memory;
    memcpy(&memory, CMSG_DATA(header), sizeof memory);
    char *shared = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, memory, 0);
    CHECK(shared != MAP_FAILED, "mmap in the helper");
    CHECK(!strcmp(shared, "from the parent"), "the memory is not shared");
    strcpy(shared, "from the helper");
    CHECK(send(HELPER_FD, "y", 1, 0) == 1, "send");
    return 0;
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "helper")) return helper();

    int pair[2];
    CHECK(!socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair), "socketpair");
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, pair[1], HELPER_FD);
    char *child_argv[] = { argv[0], "helper", NULL };
    pid_t pid;
    CHECK(!posix_spawn(&pid, "/proc/self/exe", &actions, NULL, child_argv, environ), "posix_spawn");
    close(pair[1]);

    int memory = memfd_create("handover", MFD_CLOEXEC | MFD_ALLOW_SEALING);
    CHECK(memory >= 0 && !ftruncate(memory, SIZE), "memfd_create");
    char *shared = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, memory, 0);
    CHECK(shared != MAP_FAILED, "mmap");
    strcpy(shared, "from the parent");

    char byte = 'x', control[CMSG_SPACE(sizeof(int))] = { 0 };
    struct iovec part = { &byte, 1 };
    struct msghdr message = { .msg_iov = &part, .msg_iovlen = 1, .msg_control = control, .msg_controllen = sizeof control };
    struct cmsghdr *header = CMSG_FIRSTHDR(&message);
    header->cmsg_level = SOL_SOCKET;
    header->cmsg_type = SCM_RIGHTS;
    header->cmsg_len = CMSG_LEN(sizeof memory);
    memcpy(CMSG_DATA(header), &memory, sizeof memory);
    CHECK(sendmsg(pair[0], &message, 0) == 1, "sendmsg");
    CHECK(recv(pair[0], &byte, 1, 0) == 1 && byte == 'y', "no answer");

    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status), "the helper failed");
    printf("handover: memory says \"%s\"\n", shared);
    if (strcmp(shared, "from the helper")) return 1;
    puts("handover: ok");
    return 0;
}
