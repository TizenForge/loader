#include <pthread.h>

static __thread int value = 1;
static pthread_key_t key;
static int seen;
static void at_thread_exit(void *unused) { seen = value; }
__attribute__((constructor)) static void start(void) { pthread_key_create(&key, at_thread_exit); }

static void *work(void *unused) {
    value = 5;
    pthread_setspecific(key, &seen);
    return NULL;
}

int run(void) {
    pthread_t thread;
    pthread_create(&thread, NULL, work, NULL);
    pthread_join(thread, NULL);
    return seen;
}
