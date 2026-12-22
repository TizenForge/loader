#define _GNU_SOURCE
#include <unistd.h>
#include <stdlib.h>
#include <string.h>

static int good;
__attribute__((constructor)) static void start(int argc, char **argv, char **envp) {
    good = argc == 5 && !argv[5] && strstr(argv[4], "libmain.so") && getenv("TV") && envp[0] && envp == environ;
}
int run(void) { return good; }
