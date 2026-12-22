#include <pthread.h>
#include <sys/wait.h>
#include <unistd.h>

static int status = -1;
static void *work(void *unused) {
    pid_t pid = fork();
    if (pid == 0)
        _exit(9);
    waitpid(pid, &status, 0);
    return NULL;
}
__attribute__((constructor)) static void start(void) {
    pthread_t thread;
    pthread_create(&thread, NULL, work, NULL);
    pthread_join(thread, NULL);
}
int run(void) { return WEXITSTATUS(status); }
