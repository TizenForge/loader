int dlclose(void *handle);
int run(void) { return dlclose((void *)1); }
