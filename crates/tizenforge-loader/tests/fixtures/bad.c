int defined_nowhere(void);
int bad_dependency(void);
int run(void) { return defined_nowhere() + bad_dependency(); }
