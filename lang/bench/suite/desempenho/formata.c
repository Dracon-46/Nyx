#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static char *s; static size_t n, cap = 16;
static void junta(const char *b, size_t m) { if (n + m > cap) { while (n + m > cap) cap *= 2; s = realloc(s, cap); } memcpy(s + n, b, m); n += m; }
int main(void) {
    char b[64];
    s = malloc(cap);
    for (long long i = 0; i < 2000000; i++) {
        junta(b, sprintf(b, "%lld", i * 7919 - 5000000000LL));
        junta(",", 1);
        junta(b, sprintf(b, "%.17g", (double)i + 0.125 * (double)(1 + i % 7)));
        junta(";", 1);
    }
    long long c = 0;
    for (size_t i = 0; i < n; i++) if (s[i] == '5') c++;
    printf("%zu %lld\n", n, c);
    return 0;
}
