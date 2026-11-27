#include <stdio.h>
void stream(void) {
    int current = getchar();
    current = putchar(putchar(getchar()));
}
