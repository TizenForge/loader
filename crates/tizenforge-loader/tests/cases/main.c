#include "test.h"
#include <fcntl.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

// Some cases use libraries that an earlier case leaves open, so the order has a meaning.
#define CASES(run) \
    run(scope) \
    run(app_functions) \
    run(failed_load) \
    run(tls) \
    run(names) \
    run(dl_functions) \
    run(next_symbols) \
    run(absolute_symbol) \
    run(versions) \
    run(link_maps) \
    run(program_headers) \
    run(found_object) \
    run(failed_reload) \
    run(thread_errors) \
    run(reopen) \
    run(processes) \
    run(spawn_actions) \
    run(system_programs) \
    run(low_files) \
    run(missing_program) \
    run(execvpe_after_vfork) \
    run(exec_fixed_program) \
    run(exec_lists) \
    run(failed_exec) \
    run(signals) \
    run(program_ends) \
    run(spawn_result) \
    run(clean_program) \
    run(new_libc) \
    run(many_arguments) \
    run(thread_local_program) \
    run(fork_during_load) \
    run(fork_in_constructor) \
    run(formats) \
    run(changed_files) \
    run(short_file) \
    run(cxx) \
    run(rust) \
    run(shared_code)

#define DECLARE(name) void name(void);
CASES(DECLARE)

static int failures;

void check(const char *file, int line, const char *what, int good) {
    printf("%s %s:%d %s\n", good ? "ok  " : "FAIL", file, line, what);
    fflush(stdout);
    failures += !good;
}

int absent(void) { return -1; }

void *symbol(void *handle, const char *name) {
    void *address = handle ? dlsym(handle, name) : NULL;
    return address ? address : (void *)absent;
}

void *load(const char *name) { return dlopen(name, RTLD_NOW); }

void child_path(char *path, size_t size, const char *name) {
    Dl_info info;
    dladdr(child_path, &info);
    snprintf(path, size, "%.*s/%s", (int)(strrchr(info.dli_fname, '/') - info.dli_fname), info.dli_fname, name);
}

int finish(pid_t pid, int from, char *text, size_t size) {
    size_t length = 0;
    ssize_t n;
    while (length + 1 < size && (n = read(from, text + length, size - 1 - length)) > 0)
        length += n;
    text[length] = 0;
    close(from);
    int status = -1;
    waitpid(pid, &status, 0);
    return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

int output(char **argv, char **envp, char *text, size_t size) {
    int out[2];
    pid_t pid;
    pipe2(out, O_CLOEXEC);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, out[1], 1);
    int error = posix_spawnp(&pid, argv[0], &actions, NULL, argv, envp);
    close(out[1]);
    if (error) {
        close(out[0]);
        return -error;
    }
    return finish(pid, out[0], text, size);
}

struct host {
    uint32_t abi;
    int argc;
    const char *const *argv;
    const char *data_dir, *app_dir, *package;
};

static int ends_with(const char *text, const char *end) {
    size_t length = strlen(text), size = strlen(end);
    return length >= size && strcmp(text + length - size, end) == 0;
}

__attribute__((visibility("default"))) int tizenforge_app_main(const struct host *host) {
    alarm(240);
    CHECK(host->abi == ABI);
    CHECK(host->argc > 0 && host->argv[0] != NULL && host->argv[host->argc] == NULL);
    CHECK(ends_with(host->data_dir, "/data"));
    CHECK(ends_with(host->app_dir, "/root/res/app"));
    CHECK(strcmp(host->package, "root") == 0);
#define RUN(name) name();
    CASES(RUN)
    printf("%d failures\n", failures);
    fflush(stdout);
    return failures != 0;
}
