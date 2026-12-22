#define _GNU_SOURCE
#include <dlfcn.h>

static int call(void *next) { return next ? 100 + ((int (*)(void))next)() : -1; }
int value(void) { return call(dlsym(RTLD_NEXT, "value")); }
int versioned(void) { return call(dlvsym(RTLD_NEXT, "value", "V1")); }
int absent(void) { return !dlsym(RTLD_NEXT, "versioned"); }
