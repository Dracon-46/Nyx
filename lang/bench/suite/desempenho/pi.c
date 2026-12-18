#include <stdio.h>
int main(void) {
    double s = 0.0, sinal = 1.0;
    for (long long k = 0; k < 400000000; k++) { s += sinal / (double)(2 * k + 1); sinal = -sinal; }
    printf("%lld\n", (long long)(s * 4.0 * 100000000.0));
    return 0;
}
