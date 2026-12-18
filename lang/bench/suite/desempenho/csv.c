#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static char *s; static size_t n, cap = 16;
static void junta(const char *b, size_t m) { if (n + m > cap) { while (n + m > cap) cap *= 2; s = realloc(s, cap); } memcpy(s + n, b, m); n += m; }
int main(void) {
    char b[64];
    long long x = 3;
    s = malloc(cap);
    for (long long i = 0; i < 1000000; i++) {
        x = (x * 1103515245 + 12345) % 2147483648LL;
        junta(b, sprintf(b, "%lld,%c%c%c,%lld\n", i, (int)(97 + x % 26), (int)(97 + (x / 26) % 26), (int)(97 + (x / 676) % 26), x % 100000));
    }
    long long linhas = 0, ids = 0, soma = 0, soma_a = 0;
    char *p = s, *fim = s + n;
    while (p < fim) {
        char *q;
        long long ident = strtoll(p, &q, 10);
        p = q + 1;
        char primeira = *p;
        while (*p != ',') p++;
        p++;
        long long valor = strtoll(p, &q, 10);
        p = q + 1;
        linhas++; ids += ident; soma += valor;
        if (primeira == 'a') soma_a += valor;
    }
    printf("%lld %lld %lld %lld\n", linhas, ids, soma, soma_a);
    return 0;
}
