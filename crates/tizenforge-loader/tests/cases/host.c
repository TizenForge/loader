#include "test.h"
#include <stdint.h>
#include <string.h>
#include <unistd.h>

void tizenforge_add_search_dir(const char *dir);
void tizenforge_set_glibc_lookup(uintptr_t (*lookup)(const char *name));

static int fake_parent(void) { return 777; }
static uintptr_t replace(const char *name) { return strcmp(name, "getppid") && strcmp(name, "dlclose") ? 0 : (uintptr_t)fake_parent; }

void app_functions(void) {
    char path[256];
    CHECK(load("libmore.so") == NULL);
    child_path(path, sizeof path, "more");
    void (*add)(const char *) = (void (*)(const char *))dlsym(RTLD_DEFAULT, "tizenforge_add_search_dir");
    CHECK(add == tizenforge_add_search_dir);
    CHECK(dlsym(dlopen(NULL, RTLD_LAZY), "tizenforge_add_search_dir") == (void *)add);
    add(path);
    CHECK(CALL(load("libmore.so"), "next") == 1);

    tizenforge_set_glibc_lookup(replace);
    CHECK(CALL(load("libparent.so"), "run") == 777);
    CHECK(CALL(load("libcloser.so"), "run") == 777);
    tizenforge_set_glibc_lookup(NULL);
    CHECK(CALL(load("libreal_parent.so"), "run") == getppid());
}
