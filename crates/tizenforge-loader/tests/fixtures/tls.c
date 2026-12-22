__thread int value = 100;
__thread char zero[64];
int next(void) { return ++value + zero[63]; }
