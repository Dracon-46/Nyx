#include <stdio.h>
#define N 4096
static double xs[N], ys[N]; static long long ks[N];
int main(void) {
    for (int i = 0; i < N; i++) { xs[i] = (double)(i % 17) * 0.25; ys[i] = 0.0; ks[i] = i % 31; }
    long long t = 0;
    for (long long r = 0; r < 100000; r++) {
        for (int i = 0; i < N; i++) ys[i] = ys[i] * 0.5 + xs[i];
        for (int i = 0; i < N; i++) t += ks[i] ^ r;
    }
    double s = 0.0;
    for (int i = 0; i < N; i++) s += ys[i];
    printf("%lld %lld\n", (long long)(s * 1000.0), t);
    return 0;
}
