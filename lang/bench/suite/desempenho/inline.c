#include <stdio.h>
static long long mistura(long long a, long long b) { return (a ^ b) + (a & 255); }
static long long limita(long long v) { return v & 1023; }
int main(void) {
    long long s = 0;
    for (long long i = 0; i < 300000000; i++) s += limita(mistura(i, i >> 3));
    printf("%lld\n", s);
    return 0;
}
