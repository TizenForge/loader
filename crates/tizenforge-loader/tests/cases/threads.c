#include "test.h"
#include <pthread.h>
#include <stdio.h>
#include <sys/wait.h>
#include <unistd.h>

#define TLS_LIBRARIES 24

static int (*next_tls)(void);
static volatile int stop;

static void *count_tls(void *unused) {
    int expected = 100;
    while (!stop || expected < 1000)
        if (next_tls() != ++expected)
            return "wrong value";
    return NULL;
}

void tls(void) {
    next_tls = (int (*)(void))symbol(load("libtls.so"), "next");
    pthread_t threads[4];
    for (int i = 0; i < 4; i++)
        pthread_create(&threads[i], NULL, count_tls, NULL);
    int good = 0;
    for (int i = 0; i < TLS_LIBRARIES; i++) {
        char name[32];
        snprintf(name, sizeof name, "libtls_%d.so", i);
        good += CALL(load(name), "next") == 101;
    }
    CHECK(good == TLS_LIBRARIES);
    stop = 1;
    int wrong = 0;
    for (int i = 0; i < 4; i++) {
        void *result;
        pthread_join(threads[i], &result);
        wrong += result != NULL;
    }
    CHECK(wrong == 0);
    CHECK(next_tls() == 101);
    int *value = symbol(load("libtls_0.so"), "value");
    CHECK(value != (int *)absent && *value == 101);
    CHECK(CALL(load("libtls_exit.so"), "run") == 5);
}

static void *load_again(void *unused) {
    while (!stop)
        dlclose(load("libstate.so"));
    return NULL;
}

void fork_during_load(void) {
    stop = 0;
    pthread_t thread;
    pthread_create(&thread, NULL, load_again, NULL);
    int good = 0;
    for (int i = 0; i < 20 && good == i; i++) {
        pid_t pid = fork();
        if (pid == 0) {
            alarm(60);
            _exit(CALL(load("libtail.so"), "next") == 11 ? 0 : 1);
        }
        int status;
        waitpid(pid, &status, 0);
        good += status == 0;
    }
    stop = 1;
    pthread_join(thread, NULL);
    CHECK(good == 20);
}

void fork_in_constructor(void) { CHECK(CALL(load("libfork.so"), "run") == 9); }
