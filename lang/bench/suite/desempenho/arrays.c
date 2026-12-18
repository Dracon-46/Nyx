#include <stdio.h>
#include <stdlib.h>
int main(void) {
    long long n = 30000000, cap = 16, tam = 0;
    long long *a = malloc(cap * 8);
    for (long long i = 0; i < n; i++) {
        if (tam == cap) { cap *= 2; a = realloc(a, cap * 8); }
        a[tam++] = (i * 7) % 1000;
    }
    long long s = 0;
    for (long long k = 0; k < 10; k++) for (long long i = 0; i < n; i++) s += a[i] * k;
    printf("%lld\n", s);
    return 0;
}
