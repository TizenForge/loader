#include <stdint.h>
#include <unistd.h>

pid_t (*distance)(void) = getpid;
// For a copy of this library in which the relocation of distance is R_ARM_REL32. No linker makes one here.
int relative(void) { return ((pid_t(*)(void))((uintptr_t)&distance + (uintptr_t)distance))() == getpid(); }

static int four(void) { return 4; }
static void *choose(void) { return four; }
static int hidden(void) __attribute__((ifunc("choose")));
int indirect(void) { return hidden(); }
