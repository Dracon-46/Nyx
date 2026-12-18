#include <stdio.h>
int main(void) {
    long long s = 0;
    for (long long i = 0; i < 300000000; i++) {
        long long segundos = 60LL * 60 * 24 * 365;
        long long mascara = (1LL << 10) - 1;
        s += (segundos % 1000) + (i & mascara) - (1LL << 4) * 3;
    }
    printf("%lld\n", s);
    return 0;
}
