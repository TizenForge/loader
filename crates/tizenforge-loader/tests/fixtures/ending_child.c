#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

void ending(void);
static void at_exit(void) { write(1, " atexit", 7); }
__attribute__((destructor)) static void first(void) { write(1, " program", 8); }

int main(void) {
    ending();
    atexit(at_exit);
    printf("%s %c", program_invocation_short_name, getchar());
    fflush(stdout);
    return 4;
}
