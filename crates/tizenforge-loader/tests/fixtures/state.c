static int count;
static __thread int thread_count;
__attribute__((constructor)) static void start(void) { count += 10; }
int next(void) { return ++count; }
int next_tls(void) { return ++thread_count; }
