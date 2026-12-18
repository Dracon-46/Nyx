#include <stdio.h>
#define N 512
static long long ga[N][N], gb[N][N];
int main(void) {
    long long (*g)[N] = ga, (*h)[N] = gb, x = 1;
    for (int i = 0; i < N; i++)
        for (int j = 0; j < N; j++) { x = (x * 1103515245 + 12345) % 2147483648LL; g[i][j] = (x >> 16) & 1; }
    for (int ger = 0; ger < 200; ger++) {
        for (int i = 1; i < N - 1; i++)
            for (int j = 1; j < N - 1; j++) {
                long long v = g[i-1][j-1] + g[i-1][j] + g[i-1][j+1] + g[i][j-1] + g[i][j+1] + g[i+1][j-1] + g[i+1][j] + g[i+1][j+1];
                h[i][j] = (v == 3 || (v == 2 && g[i][j] == 1)) ? 1 : 0;
            }
        long long (*t)[N] = g; g = h; h = t;
    }
    long long vivas = 0;
    for (int i = 0; i < N; i++) for (int j = 0; j < N; j++) vivas += g[i][j];
    printf("%lld\n", vivas);
    return 0;
}
