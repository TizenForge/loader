#include "test.h"
#include <stdio.h>
#include <string.h>
#include <unistd.h>

void scope(void) {
    void *a = load("libcore_a.so"), *b = load("libcore_b.so");
    CHECK(CALL(a, "run") == 'a');
    CHECK(CALL(b, "run") == 'b');
    CHECK(dlsym(b, "only_in_a") == NULL);
    CHECK(dlsym(RTLD_DEFAULT, "only_in_a") == NULL);
    CHECK(dlsym(dlopen(NULL, RTLD_NOW), "only_in_a") == NULL);
    CHECK(CALL(load("libdefault.so"), "finds_group") == 1);
    void *user = load("libuser.so");
    CHECK(CALL(user, "run") == 'd');
    CHECK(CALL(user, "dependency") == 'd');
    CHECK(dlopen("libglobal.so", RTLD_NOW | RTLD_GLOBAL) != NULL);
    void *hook = dlsym(dlopen("libglobal.so", RTLD_NOW), "hook");
    CHECK(hook && dlsym(RTLD_DEFAULT, "hook") == hook);
    CHECK(dlsym(dlopen(NULL, RTLD_NOW), "hook") == hook);
    CHECK(CALL(load("libcore_g.so"), "call_hook") == 'G');
    CHECK(load("libunderlinked.so") == NULL);
    const char *reason = dlerror();
    CHECK(reason && strstr(reason, "undefined symbols only_in_a"));
    dlclose(a);
    CHECK(dlopen("libcore_a.so", RTLD_NOW | RTLD_NOLOAD) == NULL);
}

void absolute_symbol(void) {
    void *library = load("libabsolute.so");
    CHECK(CALL(library, "run") == 0x1234);
    CHECK(dlsym(library, "absolute") == (void *)0x1234);
}

void next_symbols(void) {
    void *library = load("libwrap.so");
    CHECK(CALL(library, "value") == 105);
    CHECK(CALL(library, "versioned") == 105);
    CHECK(CALL(library, "absent") == 1);
}

void versions(void) {
    CHECK(CALL(load("libneeds_v1.so"), "run") == 1);
    CHECK(CALL(load("libneeds_v2.so"), "run") == 2);
    CHECK(CALL(load("libneeds_any.so"), "run") == 1);
    CHECK(load("libneeds_v3.so") == NULL);
    const char *reason = dlerror();
    CHECK(reason && strstr(reason, "undefined symbols versioned@V3"));
    void *library = load("libversioned.so");
    CHECK(CALL(library, "versioned") == 2);
    for (int i = 1; i <= 3; i++) {
        char version[8];
        snprintf(version, sizeof version, "V%d", i);
        int (*found)(void) = dlvsym(library, "versioned", version);
        CHECK(i == 3 ? !found && dlerror() : found && found() == i);
    }
    CHECK(dlopen("libdecoy.so", RTLD_NOW | RTLD_GLOBAL) != NULL);
    CHECK(CALL(load("libneeds_v2_late.so"), "run") == 2);
    CHECK(CALL(load("libneeds_any_late.so"), "run") == 9);
    CHECK(CALL(load("libneeds_v7.so"), "run") == 7);
}

void dl_functions(void) {
    CHECK(dlsym(RTLD_DEFAULT, "dlopen") == (void *)dlopen);
    CHECK(dlsym(RTLD_DEFAULT, "execve") == (void *)execve);
    CHECK(dlsym(RTLD_NEXT, "dlopen") == (void *)dlopen);
    void *library = load("libcaller.so");
    CHECK(dlsym(library, "getpid") == dlsym(RTLD_DEFAULT, "getpid"));
    CHECK(dlsym(library, "tizenforge_app_main") == NULL);
    CHECK(load("libcaller.so") && dlerror() == NULL);
    Dl_info info;
    void *run = dlsym(library, "run");
    CHECK(dladdr(run, &info) && info.dli_sname && !strcmp(info.dli_sname, "run") && info.dli_saddr == run);
    CHECK(dladdr((char *)run + 2, &info) && info.dli_sname && !strcmp(info.dli_sname, "run"));
    CHECK(dladdr(dlsym(RTLD_DEFAULT, "getpid"), &info) && strstr(info.dli_fname, "libc.so.6"));
}
