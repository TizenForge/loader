#include <sys/auxv.h>

static int three(void) { return 3; }
static int wrong(void) { return -3; }
static void *resolve(unsigned long hwcap) { return hwcap == getauxval(AT_HWCAP) ? three : wrong; }
int chosen(void) __attribute__((ifunc("resolve")));
int run(void) { return chosen(); }
