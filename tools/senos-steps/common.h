/* What the SenOS bring-up steps share (docs/browser.md, "First run on SenOS"). */
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

/* The sandbox lets a program ask only for what its manifest names (docs/sandbox-design.md, "Manifest"): these
 * ask for "All files" (bit 1), to read the libraries under /lib and /usr while SenOS has no rule for them. */
#ifndef APP_ASKS
#define APP_ASKS "2" /* the request bits: 2 All files, 4 Network */
#endif
__asm__(".pushsection .note.c3os, \"a\", %note\n\t.balign 4\n\t.4byte 5, 16, 1\n\t.asciz \"c3os\"\n\t.balign 4\n\t"
        ".2byte 1, 16\n\t.4byte " APP_ASKS ", 0, 0\n\t.popsection");

static inline double now_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

/* This process's line of /proc/procs, under its header */
static inline void print_memory(void)
{
    FILE *f = fopen("/proc/procs", "r");
    if (!f) { printf("memory: /proc/procs: %s\n", strerror(errno)); return; }
    char line[512];
    for (int i = 0; fgets(line, sizeof line, f); i++)
        if (!i || atoi(line) == getpid()) fputs(line, stdout);
    fclose(f);
}

/* What the runs must have in the environment: no JIT, no Gigacage, no WebKit sandbox; a GL driver without LLVM */
static inline void set_environment(void)
{
    setenv("JSC_useJIT", "false", 1);
    setenv("GIGACAGE_ENABLED", "0", 1);
    setenv("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS", "1", 1);
    setenv("GALLIUM_DRIVER", "softpipe", 1);
    setvbuf(stdout, NULL, _IOLBF, 0);
}
