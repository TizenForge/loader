#include <stdio.h>

int tizenforge_app_main(void *host) {
    fprintf(stderr, "text on stderr\n");
    return -3;
}
