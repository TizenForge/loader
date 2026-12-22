#include "test.h"
#include <errno.h>
#include <fcntl.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

void exec_lists(void) {
    char path[256], text[256];
    char *argv[] = {"child", "a", NULL}, *envp[] = {"CHILD=list", NULL};
    child_path(path, sizeof path, "child");
    setenv("CHILD", "own", 1);
    for (int kind = 0; kind < 5; kind++) {
        int out[2];
        pipe(out);
        pid_t pid = fork();
        if (pid == 0) {
            dup2(open("/dev/null", O_RDONLY), 0);
            dup2(out[1], 1);
            chdir("/");
            if (kind == 0)
                execl(path, "child", "a", "b", "c", "d", NULL);
            else if (kind == 1)
                execlp("child", "child", "a", NULL);
            else if (kind == 3)
                execvp("child", argv);
            else if (kind == 4)
                execv(path, argv);
            else
                execle(path, "child", "a", "b", "c", NULL, envp);
            _exit(1);
        }
        close(out[1]);
        CHECK(finish(pid, out[0], text, sizeof text) == 42);
        CHECK(strcmp(text, kind == 2 ? "a list /  member" : "a own /  member") == 0);
    }
}

void failed_exec(void) {
    char path[256], *argv[] = {"broken", NULL}, *envp[] = {NULL};
    child_path(path, sizeof path, "broken");
    CHECK(execve(path, argv, envp) == -1 && errno == ENOEXEC);
    CHECK(getenv("CHILD") != NULL);
    CHECK(dlsym(RTLD_DEFAULT, "tizenforge_app_main") != NULL);
}

static void parent_end(void) { write(1, " parent", 7); }

void program_ends(void) {
    char text[64], *ends[] = {"return", "exit"};
    atexit(parent_end);
    for (int i = 0; i < 2; i++) {
        char expected[16], *argv[] = {"child", ends[i], NULL};
        snprintf(expected, sizeof expected, " end%s", ends[i]);
        CHECK(output(argv, environ, text, sizeof text) == 3);
        CHECK(strcmp(text, expected) == 0);
    }
}

void clean_program(void) {
    char text[128], *argv[] = {"/some/folder/ending_child", NULL}, path[256];
    child_path(path, sizeof path, "ending_child");
    int in[2], out[2], own = dup(0);
    dup2(open("/dev/null", O_RDONLY), 0);
    CHECK(getchar() == EOF && feof(stdin));
    pipe(in);
    pipe(out);
    write(in[1], "x", 1);
    close(in[1]);
    pid_t pid = fork();
    if (pid == 0) {
        dup2(in[0], 0);
        dup2(out[1], 1);
        execve(path, argv, environ);
        _exit(1);
    }
    close(in[0]);
    close(out[1]);
    CHECK(finish(pid, out[0], text, sizeof text) == 4);
    CHECK(strcmp(text, "ending_child x atexit program library") == 0);
    clearerr(stdin);
    dup2(own, 0);
    close(own);
}

void new_libc(void) {
    char text[64], *parsed[] = {"x", "-a", "b", NULL}, *argv[] = {"child", "options", "-v", NULL};
    while (getopt(3, parsed, "a") != -1) {}
    CHECK(optind == 2);
    setlocale(LC_ALL, "C.UTF-8");
    CHECK(MB_CUR_MAX > 1);
    FILE *file = fopen("buffered", "w");
    fputs("file", file);
    printf("buffered text\n");
    int status = output(argv, environ, text, sizeof text);
    CHECK(status == 5);
    CHECK(strcmp(text, "v 2 1") == 0);
    fclose(file);
    struct stat info;
    CHECK(stat("buffered", &info) == 0 && info.st_size == 4);
    CHECK(optind == 2 && MB_CUR_MAX > 1);
    setlocale(LC_ALL, "C");
}

void many_arguments(void) {
    static char *argv[70002];
    char text[64], *envp[] = {"CHILD=many", NULL};
    for (int i = 0; i < 70001; i++)
        argv[i] = "x";
    argv[0] = "child";
    argv[1] = "many";
    CHECK(output(argv, envp, text, sizeof text) == -E2BIG);
    for (int count = 6000; count < 6002; count++) {
        char expected[64];
        argv[count - 1] = "last";
        argv[count] = NULL;
        snprintf(expected, sizeof expected, "%d last many", count);
        CHECK(output(argv, envp, text, sizeof text) == 0);
        CHECK(strcmp(text, expected) == 0);
        argv[count - 1] = argv[count] = "x";
    }
}

void thread_local_program(void) {
    char text[64], *argv[] = {"child_tls", "options", "-v", NULL};
    CHECK(output(argv, environ, text, sizeof text) == 5);
    CHECK(strcmp(text, "v 2 1") == 0);
    argv[0] = "libchild_tls.so";
    CHECK(output(argv, environ, text, sizeof text) == 5);
    CHECK(strcmp(text, "v 2 1") == 0);
    argv[0] = "child_tls_static";
    CHECK(output(argv, environ, text, sizeof text) == -ENOEXEC);
    argv[0] = "child_tls_literal";
    CHECK(output(argv, environ, text, sizeof text) == 5);
    char *loop[] = {"child_tls_loop", "1100", NULL};
    CHECK(output(loop, environ, text, sizeof text) == 5);
    CHECK(strcmp(text, "loop-ok") == 0);
}

void exec_fixed_program(void) {
    char text[64], *argv[] = {"child_exec", "options", "-v", NULL};
    CHECK(output(argv, environ, text, sizeof text) == 5);
    CHECK(strcmp(text, "v 2 1") == 0);
}

void execvpe_after_vfork(void) {
    char text[256], *argv[] = {"child", "one", NULL}, *envp[] = {"CHILD=yes", NULL};
    int out[2];
    pipe(out);
    pid_t pid = vfork();
    if (pid == 0) {
        dup2(open("/dev/null", O_RDONLY), 0);
        dup2(out[1], 1);
        execvpe("child", argv, envp);
        _exit(1);
    }
    close(out[1]);
    CHECK(finish(pid, out[0], text, sizeof text) == 42);
    CHECK(CALL(load("libcore_a.so"), "run") == 'a');
}
