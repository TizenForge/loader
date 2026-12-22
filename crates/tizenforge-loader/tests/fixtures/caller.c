#include <unistd.h>

int run(void) { return getppid() != -77; }
