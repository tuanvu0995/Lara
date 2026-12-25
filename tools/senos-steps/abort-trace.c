/* Preloaded into a program that aborts without saying why (LD_PRELOAD): says who called abort(), and which
 * program starts and socket pairs failed before. For bringing Lara up; SenOS has no strace. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

void abort(void)
{
    int error = errno;
    dprintf(2, "trace: abort() in pid %d, errno %d (%s), called from:\n", getpid(), error, strerror(error));
    void *frames[24];
    int n = backtrace(frames, 24);
    for (int i = 0; i < n; i++) {
        Dl_info at;
        if (dladdr(frames[i], &at) && at.dli_fname)
            dprintf(2, "trace:   %s + %#lx %s\n", at.dli_fname, (unsigned long)((char *)frames[i] - (char *)at.dli_fbase),
                    at.dli_sname ? at.dli_sname : "");
        else dprintf(2, "trace:   %p\n", frames[i]);
    }
    _exit(134);
}

int posix_spawn(pid_t *pid, const char *path, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *attributes,
                char *const argv[], char *const envp[])
{
    int (*real)(pid_t *, const char *, const posix_spawn_file_actions_t *, const posix_spawnattr_t *, char *const[],
                char *const[]) = dlsym(RTLD_NEXT, "posix_spawn");
    int error = real(pid, path, actions, attributes, argv, envp);
    dprintf(2, "trace: posix_spawn %s -> %s\n", path, error ? strerror(error) : "ok");
    return error;
}

int socketpair(int domain, int type, int protocol, int ends[2])
{
    int (*real)(int, int, int, int[2]) = dlsym(RTLD_NEXT, "socketpair");
    int result = real(domain, type, protocol, ends);
    if (result) dprintf(2, "trace: socketpair(%d, %#x, %d) -> %s\n", domain, type, protocol, strerror(errno));
    return result;
}
