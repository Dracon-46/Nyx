#include <stdio.h>
#include <stdlib.h>
int main(void) {
    long long n = 10000000, *a = malloc(n * 8), *b = malloc(n * 8), s = 0;
    for (long long i = 0; i < n; i++) { a[i] = i % 1000; b[i] = 0; }
    for (long long r = 0; r < 30; r++) {
        a[r] = r * 3;
        for (long long i = 0; i < n; i++) b[i] = a[i];
        s += b[(r * 7919) % n] + b[r];
    }
    printf("%lld\n", s);
    return 0;
}
