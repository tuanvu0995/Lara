/* Ladder step 1: a dynamically linked program. Prints what the loader and glibc were given by the kernel. */
#include <stdio.h>
#include <sys/auxv.h>
#include <sys/utsname.h>

int main(int argc, char **argv)
{
    struct utsname u;
    if (uname(&u)) { perror("uname"); return 1; }
    printf("hello: %d argument(s), %s\n", argc - 1, argv[0]);
    printf("hello: kernel %s %s %s\n", u.sysname, u.release, u.machine);
    printf("hello: page %lu, hwcap %#lx, hwcap2 %#lx\n", getauxval(AT_PAGESZ), getauxval(AT_HWCAP),
           getauxval(AT_HWCAP2));
    puts("hello: ok");
    return 0;
}
