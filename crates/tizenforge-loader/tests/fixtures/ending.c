#include <unistd.h>

void ending(void) {}
__attribute__((destructor)) static void at_end(void) { write(1, " library", 8); }
