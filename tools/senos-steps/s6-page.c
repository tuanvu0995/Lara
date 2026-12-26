/* Step 6, the first page: plays the part of Lara's window towards lara-web (web/lara-web/protocol.h). Asks for a
 * view, loads a page given in the address itself, prints what comes back, writes the first full picture to a file
 * and leaves. The program of an app whose libexec/ holds lara-web and WebKit's processes. */
#include <poll.h>
#include <signal.h>
#include <spawn.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include "common.h"
#include "../../web/lara-web/protocol.h"

extern char **environ;
#define WIDTH 640
#define HEIGHT 360
#define PAGE "data:text/html,<body style='margin:0;background:%23206040'><h1 style='color:white;font:48px sans-serif;margin:40px'>Lara on SenOS</h1>" \
    "<script>let t=Date.now(),s=0;for(let i=0;i<3000000;i++)s=(s+((i*3)^(i>>2)))|0;document.title='loop '+(Date.now()-t)+' ms'</script>"

static void say(int fd, uint32_t type, uint32_t view, int a, int b, const char *text)
{
    static char packet[LARA_MESSAGE_MAX];
    struct lara_header header = { type, view, { a, b, 0, 0 } };
    size_t length = text ? strlen(text) : 0;
    memcpy(packet, &header, sizeof header);
    if (length) memcpy(packet + sizeof header, text, length);
    if (send(fd, packet, sizeof header + length, 0) < 0) printf("page: send: %s\n", strerror(errno));
}

/* app.elf [jit] [url]
 * app.elf        the JIT off
 * app.elf jit    the JIT left on: WebKit's web process needs the jit right for it (app.jit) */
int main(int argc, char **argv)
{
    set_environment();
    if (argc > 1 && !strcmp(argv[1], "jit")) setenv("JSC_useJIT", "true", 1), argc--, argv++;
    const char *url = argc > 1 ? argv[1] : PAGE;
    /* the app's folder: where this program is (/data/apps/<id>/app.elf), so that any app can be the test */
    char app[256], engine[300], libs[320];
    snprintf(app, sizeof app, "%s", argv[0][0] == '/' ? argv[0] : "/data/apps/step6/app.elf");
    *strrchr(app, '/') = 0;
    snprintf(engine, sizeof engine, "%s/libexec/lara-web", app);
    /* the engine: the library package `webkit` when installed, else a copy in the app's own lib/ */
    if (!access("/data/apps/webkit/libexec", F_OK))
        snprintf(libs, sizeof libs, "/data/apps/webkit/lib:/data/apps/webkit/lib/pulseaudio:/data/apps/webkit/lib/libproxy:/data/codecs/ffmpeg63/lib");
    else
        snprintf(libs, sizeof libs, "%s/lib", app);
    setenv("LD_LIBRARY_PATH", libs, 1);
    setenv("G_MESSAGES_DEBUG", "all", 0);
    const char *data = getenv("C3_APPDATA");
    printf("page: start, data folder %s\n", data ? data : "(none)");
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) { printf("page: FAIL socketpair: %s\n", strerror(errno)); return 1; }
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, pair[1], LARA_SOCKET_FD);
    char *arguments[] = { engine, NULL };
    pid_t pid;
    double started = now_ms();
    int error = posix_spawn(&pid, engine, &actions, NULL, arguments, environ);
    if (error) { printf("page: FAIL cannot start lara-web: %s\n", strerror(error)); return 1; }
    close(pair[1]);

    const uint32_t *pixels = NULL;
    int width = 0, height = 0, frames = 0, titled = 0, loaded = 0, done = 0;
    /* a page whose address ends in "#wait" is followed until its title starts with "done:" (a media test) */
    int wait = strlen(url) > 5 && !strcmp(url + strlen(url) - 5, "#wait");
    for (;;) {
        struct pollfd ready = { pair[0], POLLIN, 0 };
        if (poll(&ready, 1, 1000) <= 0) {
            int status;
            if (waitpid(pid, &status, WNOHANG) == pid) {
                printf("page: FAIL lara-web ended, %s %d\n", WIFSIGNALED(status) ? "signal" : "status",
                       WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
                return 1;
            }
            if (now_ms() - started > 180000) { puts("page: FAIL no picture in 180 s"); break; }
            continue;
        }
        static char packet[LARA_MESSAGE_MAX + 1];
        union { struct cmsghdr header; char bytes[CMSG_SPACE(sizeof(int))]; } control;
        struct iovec part = { packet, LARA_MESSAGE_MAX };
        struct msghdr message = { .msg_iov = &part, .msg_iovlen = 1, .msg_control = control.bytes, .msg_controllen = sizeof control.bytes };
        ssize_t length = recvmsg(pair[0], &message, 0);
        if (length < (ssize_t)sizeof(struct lara_header)) {
            int status = 0;
            waitpid(pid, &status, 0);
            printf("page: FAIL lara-web closed the socket; it ended with %s %d\n", WIFSIGNALED(status) ? "signal" : "status",
                   WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
            return 1;
        }
        struct lara_header h;
        memcpy(&h, packet, sizeof h);
        packet[length] = 0;
        const char *text = packet + sizeof h;
        double at = (now_ms() - started) / 1000;
        printf("page: %6.1f s  message %u view %u  %d %d %d %d  %.60s\n", at, h.type, h.view, h.value[0], h.value[1], h.value[2], h.value[3], text);
        if (h.type == LARA_TITLE && !strncmp(text, "loop", 4)) titled = 1;
        if (h.type == LARA_TITLE && !strncmp(text, "done:", 5)) { printf("page: title %s\n", text); done = 1; }
        if (h.type == LARA_LOADING && h.value[0] == 0) loaded = 1;
        if (h.type == LARA_FAILED) { printf("page: FAIL the load failed (%s): %s\n", h.value[0] ? "certificate" : "other", text); break; }
        if (h.type == LARA_HELLO) {
            say(pair[0], LARA_CREATE, 1, WIDTH, HEIGHT, NULL);
            say(pair[0], LARA_SHOW, 1, 1, 0, NULL);
            say(pair[0], LARA_LOAD, 1, 0, 0, url);
        } else if (h.type == LARA_SURFACE) {
            struct cmsghdr *rights = CMSG_FIRSTHDR(&message);
            if (!rights || rights->cmsg_type != SCM_RIGHTS) { puts("page: FAIL no descriptor with the surface"); return 1; }
            int fd;
            memcpy(&fd, CMSG_DATA(rights), sizeof fd);
            width = h.value[0];
            height = h.value[1];
            pixels = mmap(NULL, (size_t)width * height * 4, PROT_READ, MAP_SHARED, fd, 0);
            if (pixels == MAP_FAILED) { printf("page: FAIL mmap of the surface: %s\n", strerror(errno)); return 1; }
        } else if (h.type == LARA_FRAME && pixels) {
            frames++;
            size_t at_text = (size_t)100 * width + 100, corner = (size_t)(height - 5) * width + (width - 5);
            printf("page: frame %d: corner pixel %08x, pixel (100,100) %08x\n", frames, pixels[corner], pixels[at_text]);
            char path[512];
            snprintf(path, sizeof path, "%s/frame.raw", data ? data : "/tmp");
            FILE *f = fopen(path, "w");
            if (f) { fwrite(pixels, 4, (size_t)width * height, f); fclose(f); printf("page: wrote %s %dx%d\n", path, width, height); }
            else printf("page: cannot write %s: %s\n", path, strerror(errno));
            say(pair[0], LARA_FRAME_DONE, 1, 0, 0, NULL);
            /* the local page says when its script has run; another page: some frames after it has finished */
            if (wait ? done : url != PAGE ? loaded && frames > 1 : (pixels[corner] & 0xffffff) == 0x206040 && titled) break;
        }
    }
    FILE *procs = fopen("/proc/procs", "r");
    if (procs) {
        char line[512];
        while (fgets(line, sizeof line, procs)) if (strstr(line, app) || !strncmp(line, "PID", 3)) fputs(line, stdout);
        fclose(procs);
    }
    printf("page: %d frames%s\n", frames, frames ? ", ok" : ", FAIL");
    kill(pid, SIGKILL);
    return 0;
}
