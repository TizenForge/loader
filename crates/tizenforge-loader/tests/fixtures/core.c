int name(void) { return NAME; }
int run(void) { return name(); }
#ifdef ONLY
int ONLY(void) { return NAME; }
#endif
int hook(void) { return NAME; }
int call_hook(void) { return hook(); }
