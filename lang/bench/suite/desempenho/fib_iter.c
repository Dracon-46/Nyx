#include <stdio.h>
int main(void) {
    long long m = 1000000007, a = 0, b = 1;
    for (long long i = 0; i < 300000000; i++) { long long c = (a + b) % m; a = b; b = c; }
    printf("%lld\n", a);
    return 0;
}
