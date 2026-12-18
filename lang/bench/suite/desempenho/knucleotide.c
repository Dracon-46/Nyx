#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define T 65536
static const char *chave[T]; static long long valor[T]; static long long tam;
static unsigned h(const char *s, int k) { unsigned x = 2166136261u; for (int i = 0; i < k; i++) { x ^= (unsigned char)s[i]; x *= 16777619u; } return x; }
static long long *slot(const char *s, int k, int cria) {
    unsigned i = h(s, k) & (T - 1);
    while (chave[i]) { if (!memcmp(chave[i], s, k)) return &valor[i]; i = (i + 1) & (T - 1); }
    if (!cria) return 0;
    chave[i] = s; valor[i] = 0; tam++;
    return &valor[i];
}
static void conta(const char *s, long long n, int k, const char *alvo) {
    memset(chave, 0, sizeof chave); tam = 0;
    for (long long i = 0; i + k <= n; i++) (*slot(s + i, k, 1))++;
    long long *p = slot(alvo, k, 0);
    printf("%d %lld %lld\n", k, tam, p ? *p : 0);
}
int main(void) {
    long long n = 5000000, x = 42;
    char *s = malloc(n + 1);
    for (long long i = 0; i < n; i++) { x = (x * 1103515245 + 12345) % 2147483648LL; s[i] = "ACGT"[(x >> 16) % 4]; }
    int ks[] = {1, 2, 3, 4, 6};
    for (int i = 0; i < 5; i++) conta(s, n, ks[i], "GGTATTTTAATT");
    return 0;
}
