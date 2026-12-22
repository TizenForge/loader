#define _GNU_SOURCE
#include <dlfcn.h>

int only_in_default(void) { return 1; }
int finds_group(void) {
    return dlsym(RTLD_DEFAULT, "only_in_default") && dlsym(RTLD_DEFAULT, "dependency") && !dlsym(RTLD_DEFAULT, "only_in_a");
}
