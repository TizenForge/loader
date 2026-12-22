#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

__thread int value = 5;

int main(int argc, char **argv) {
    if (value != 5)
        return 2;
    if (argc > 1) {
        int remaining = atoi(argv[1]);
        if (remaining > 0) {
            char next[16];
            snprintf(next, sizeof next, "%d", remaining - 1);
            char *args[] = {"child_tls_loop", next, NULL};
            value = remaining;
            execvp("child_tls_loop", args);
            return 3;
        }
    }
    printf("loop-ok");
    return 5;
}
