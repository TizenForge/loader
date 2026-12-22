#define _GNU_SOURCE
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void at_end(void) { write(1, " end", 4); }

#ifdef THREAD_LOCAL
__thread int value = 5;
#else
static int value = 5;
#endif

int main(int argc, char **argv) {
    if (!strcmp(argv[1], "options")) {
        int option = getopt(argc - 1, argv + 1, "v");
        printf("%c %d %d", option, optind, (int)MB_CUR_MAX);
        return value;
    }
    if (!strcmp(argv[1], "state")) {
        char folder[256];
        sigset_t mask;
        sigprocmask(SIG_SETMASK, NULL, &mask);
        printf("%s %s %s %s %s %s", getcwd(folder, sizeof folder), sigismember(&mask, SIGUSR1) ? "blocked" : "free",
               signal(SIGUSR2, SIG_DFL) == SIG_DFL ? "default" : "ignored", getsid(0) == getpid() ? "session" : "member",
               fcntl(0, F_GETFD) < 0 ? "closed" : "open", fcntl(200, F_GETFD) < 0 ? "closed" : "open");
        return 0;
    }
    if (!strcmp(argv[1], "policy")) {
        printf("%d", sched_getscheduler(0));
        return 0;
    }
    if (!strcmp(argv[1], "many")) {
        printf("%d %s %s", argc, argv[argc - 1], getenv("CHILD"));
        return 0;
    }
    if (!strcmp(argv[1], "wait")) {
        write(1, "ready", 5);
        close(1);
        for (;;)
            pause();
    }
    if (!strcmp(argv[1], "exit") || !strcmp(argv[1], "return")) {
        atexit(at_end);
        printf("%s", argv[1]);
        if (argv[1][0] == 'e')
            exit(3);
        return 3;
    }
    char input[64], folder[256];
    size_t length = 0;
    ssize_t n;
    while ((n = read(0, input + length, sizeof input - 1 - length)) > 0)
        length += n;
    input[length] = 0;
    printf("%s %s %s %s %s", argv[1], getenv("CHILD"), getcwd(folder, sizeof folder), input, getpgrp() == getpid() ? "leader" : "member");
    return 42;
}
