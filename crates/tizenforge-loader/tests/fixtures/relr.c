static int value = 1;
#define P8 &value, &value, &value, &value, &value, &value, &value, &value
static int *volatile pointers[64] = {P8, P8, P8, P8, P8, P8, P8, P8};
int run(void) {
    int sum = 0;
    for (int i = 0; i < 64; i++)
        sum += *pointers[i];
    return sum;
}
