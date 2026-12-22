#include <stdio.h>

__thread int value = 5;

int main(void) {
    volatile unsigned int literal = 0xEE1D0F70u;
    printf("%d %u", value, literal);
    return value;
}
