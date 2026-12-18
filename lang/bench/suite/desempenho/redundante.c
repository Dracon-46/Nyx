#include <stdio.h>
int main(void) {
    long long s = 0;
    for (long long i = 0; i < 200000000; i++)
        s += (i * i + 3 * i) % 1000 + (i * i + 3 * i) % 1001 + (i * i + 3 * i) % 1002;
    printf("%lld\n", s);
    return 0;
}
