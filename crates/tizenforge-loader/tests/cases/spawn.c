#include "test.h"
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static void on_signal(int number) {}

void processes(void) {
    char text[256];
    char *argv[] = {"child", "one", NULL}, *envp[] = {"CHILD=yes", NULL};
    for (int search = 0; search < 2; search++) {
        int in[2], out[2];
        pid_t pid = -1;
        pipe2(in, O_CLOEXEC);
        pipe2(out, O_CLOEXEC);
        posix_spawn_file_actions_t actions;
        posix_spawn_file_actions_init(&actions);
        posix_spawn_file_actions_adddup2(&actions, in[0], 0);
        posix_spawn_file_actions_adddup2(&actions, out[1], 1);
        posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0);
        posix_spawn_file_actions_addchdir_np(&actions, "/");
        posix_spawnattr_t attr;
        posix_spawnattr_init(&attr);
        posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP);
        char path[256];
        child_path(path, sizeof path, "child");
        int error = search ? posix_spawnp(&pid, "child", &actions, &attr, argv, envp) : posix_spawn(&pid, path, &actions, &attr, argv, envp);
        CHECK(error == 0);
        close(in[0]);
        close(out[1]);
        write(in[1], "input", 5);
        close(in[1]);
        int status = finish(pid, out[0], text, sizeof text);
        CHECK(status == 42);
        CHECK(strcmp(text, "one yes / input leader") == 0);
    }
}

void spawn_actions(void) {
    char text[256], *argv[] = {"child", "state", NULL};
    int out[2], folder = open("/", O_RDONLY | O_CLOEXEC);
    pid_t pid = -1;
    pipe2(out, O_CLOEXEC);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addfchdir_np(&actions, folder);
    posix_spawn_file_actions_addclose(&actions, 0);
    posix_spawn_file_actions_addopen(&actions, 200, "/dev/null", O_RDONLY, 0);
    posix_spawn_file_actions_adddup2(&actions, out[1], out[1]);
    posix_spawn_file_actions_adddup2(&actions, out[1], 1);
    sigset_t blocked, defaults;
    sigemptyset(&blocked);
    sigaddset(&blocked, SIGUSR1);
    sigemptyset(&defaults);
    sigaddset(&defaults, SIGUSR2);
    posix_spawnattr_t attr;
    posix_spawnattr_init(&attr);
    posix_spawnattr_setsigmask(&attr, &blocked);
    posix_spawnattr_setsigdefault(&attr, &defaults);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSID | POSIX_SPAWN_RESETIDS);
    signal(SIGUSR2, SIG_IGN);
    CHECK(posix_spawnp(&pid, "child", &actions, &attr, argv, environ) == 0);
    signal(SIGUSR2, SIG_DFL);
    close(folder);
    close(out[1]);
    CHECK(finish(pid, out[0], text, sizeof text) == 0);
    CHECK(strcmp(text, "/ blocked default session closed open") == 0);

    argv[1] = "policy";
    struct sched_param priority = {0};
    posix_spawnattr_setschedparam(&attr, &priority);
    posix_spawnattr_setschedpolicy(&attr, SCHED_OTHER);
    int policy = sched_getscheduler(0);
    CHECK(sched_setscheduler(0, SCHED_BATCH, &priority) == 0);
    for (int i = 0; i < 2; i++) {
        pipe2(out, O_CLOEXEC);
        posix_spawn_file_actions_init(&actions);
        posix_spawn_file_actions_adddup2(&actions, out[1], 1);
        posix_spawnattr_setflags(&attr, i ? POSIX_SPAWN_SETSCHEDULER | POSIX_SPAWN_SETSCHEDPARAM : POSIX_SPAWN_SETSCHEDPARAM);
        CHECK(posix_spawnp(&pid, "child", &actions, &attr, argv, environ) == 0);
        close(out[1]);
        CHECK(finish(pid, out[0], text, sizeof text) == 0);
        CHECK(atoi(text) == (i ? SCHED_OTHER : SCHED_BATCH));
    }
    sched_setscheduler(0, policy, &priority);
    priority.sched_priority = 1;
    posix_spawnattr_setschedparam(&attr, &priority);
    CHECK(posix_spawnp(&pid, "child", NULL, &attr, argv, environ) == EINVAL);
}

void system_programs(void) {
    char text[64], *argv[] = {"sh", "-c", "echo $0 $CHILD; exit 7", NULL}, *envp[] = {"CHILD=system", NULL};
    CHECK(output(argv, environ, text, sizeof text) == 7);
    argv[0] = "/bin/sh";
    CHECK(output(argv, envp, text, sizeof text) == 7 && !strcmp(text, "/bin/sh system\n"));
    pid_t pid;
    int status = 0;
    CHECK(posix_spawn(&pid, "/bin/sh", NULL, NULL, argv, envp) == 0 && waitpid(pid, &status, 0) == pid && WEXITSTATUS(status) == 7);
    for (int kind = 0; kind < 5; kind++) {
        pid = fork();
        if (pid == 0) {
            if (kind == 0)
                execv("/bin/sh", argv);
            else if (kind == 1)
                execve("/bin/sh", argv, envp);
            else if (kind == 2)
                execvp("sh", argv);
            else if (kind == 3)
                execvpe("/bin/sh", argv, envp);
            else
                execlp("sh", "sh", "-c", "exit 7", NULL);
            _exit(1);
        }
        CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 7);
    }
}

void low_files(void) {
    char text[256], *argv[] = {"child", "exit", NULL};
    int out[2];
    pid_t pid = -1;
    pipe2(out, O_CLOEXEC);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, out[1], 1);
    for (int fd = 3; fd < 20; fd++)
        posix_spawn_file_actions_adddup2(&actions, 1, fd);
    CHECK(posix_spawnp(&pid, "child", &actions, NULL, argv, environ) == 0);
    close(out[1]);
    CHECK(finish(pid, out[0], text, sizeof text) == 3);
    CHECK(strcmp(text, " endexit") == 0);
}

void missing_program(void) {
    char *argv[] = {"child", NULL};
    // qemu-user runs vfork as fork, and glibc then cannot return the error of the child.
    pid_t pid;
    int status = 0, error = posix_spawn(&pid, "/nonexistent", NULL, NULL, argv, environ);
    if (error == 0)
        waitpid(pid, &status, 0);
    CHECK(error == ENOENT || WEXITSTATUS(status) == 127);
}

void spawn_result(void) {
    char *broken[] = {"broken", NULL}, *wait[] = {"child", "wait", NULL};
    pid_t pid = -1;
    CHECK(posix_spawnp(&pid, "broken", NULL, NULL, broken, environ) == ENOEXEC && pid == -1);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addopen(&actions, 0, "/nonexistent", O_RDONLY, 0);
    CHECK(posix_spawnp(&pid, "child", &actions, NULL, wait, environ) == ENOENT);

    signal(SIGTERM, on_signal);
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addopen(&actions, 1, "/dev/null", O_WRONLY, 0);
    posix_spawnattr_t attr;
    posix_spawnattr_init(&attr);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP);
    sigset_t before, after;
    sigprocmask(SIG_SETMASK, NULL, &before);
    CHECK(posix_spawnp(&pid, "child", &actions, &attr, wait, environ) == 0);
    sigprocmask(SIG_SETMASK, NULL, &after);
    CHECK(memcmp(&before, &after, 8) == 0);
    CHECK(getpgid(pid) == pid);
    kill(pid, SIGTERM);
    int status = 0;
    for (int i = 0; i < 3000 && waitpid(pid, &status, WNOHANG) == 0; i++)
        usleep(20000);
    CHECK(WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM);
    kill(pid, SIGKILL);
}

void signals(void) {
    signal(SIGTERM, on_signal);
    int out[2];
    pipe2(out, O_CLOEXEC);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, out[1], 1);
    char ready[8], *argv[] = {"child", "wait", NULL};
    pid_t pid;
    CHECK(posix_spawnp(&pid, "child", &actions, NULL, argv, environ) == 0);
    close(out[1]);
    CHECK(read(out[0], ready, sizeof ready) == 5);
    close(out[0]);
    kill(pid, SIGTERM);
    for (int i = 0; i < 1200 && kill(pid, 0) == 0; i++) {
        int status;
        if (waitpid(pid, &status, WNOHANG) == pid) {
            CHECK(WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM);
            return;
        }
        usleep(50000);
    }
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
    CHECK(!"SIGTERM stops the child");
}
