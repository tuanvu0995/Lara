/* The child of step 5: one message on the descriptor it was given. */
#include <sys/socket.h>
#include "common.h"

int main(void)
{
    if (send(3, "hello", 5, 0) != 5) { printf("child: send: %s\n", strerror(errno)); return 1; }
    return 0;
}
