/* Step 2: loads WebKit and everything it names, asks its version and leaves. No page. */
#include <dlfcn.h>
#include "common.h"

int main(void)
{
    set_environment();
    puts("s2: start");
    print_memory();
    double before = now_ms();
    void *webkit = dlopen("libWPEWebKit-2.0.so.1", RTLD_NOW);
    double took = now_ms() - before;
    if (!webkit) { printf("s2: FAIL after %.0f ms: %s (errno %s)\n", took, dlerror(), strerror(errno)); return 1; }
    printf("s2: dlopen took %.0f ms\n", took);
    unsigned (*major)(void) = dlsym(webkit, "webkit_get_major_version");
    unsigned (*minor)(void) = dlsym(webkit, "webkit_get_minor_version");
    unsigned (*micro)(void) = dlsym(webkit, "webkit_get_micro_version");
    if (!major || !minor || !micro) { puts("s2: FAIL no version functions"); return 1; }
    printf("s2: WebKit %u.%u.%u\n", major(), minor(), micro());
    print_memory();
    int mappings = 0;
    char line[512];
    FILE *maps = fopen("/proc/self/maps", "r");
    if (maps) {
        while (fgets(line, sizeof line, maps)) mappings++;
        fclose(maps);
        printf("s2: %d mappings\n", mappings);
    } else printf("s2: /proc/self/maps: %s\n", strerror(errno));
    puts("s2: ok");
    return 0;
}
