int first(void) { return 1; }
int second(void) { return 2; }
__asm__(".symver first,versioned@V1\n.symver second,versioned@@V2");
