#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static char *s; static size_t n, cap = 16, p;
static long long c[3];
static void junta(const char *b, size_t m) { if (n + m > cap) { while (n + m > cap) cap *= 2; s = realloc(s, cap); } memcpy(s + n, b, m); n += m; }
static void espacos(void) { while (p < n && (s[p] == ' ' || s[p] == '\n')) p++; }
static void espera(char b) { if (s[p] != b) { printf("json inválido na posição %zu\n", p); exit(1); } p++; }
static void texto(void) { espera('"'); while (s[p] != '"') { if (s[p] == '\\') p++; p++; } p++; }
static long long valor(void) {
    espacos();
    char b = s[p];
    if (b == '{') {
        p++; long long total = 0; espacos();
        if (s[p] == '}') { p++; return 0; }
        for (;;) {
            espacos(); texto(); c[0]++; espacos(); espera(':');
            total += valor(); espacos();
            if (s[p] == ',') p++; else { espera('}'); return total; }
        }
    }
    if (b == '[') {
        p++; long long total = 0; espacos();
        if (s[p] == ']') { p++; return 0; }
        for (;;) {
            total += valor(); espacos();
            if (s[p] == ',') p++; else { espera(']'); return total; }
        }
    }
    if (b == '"') { texto(); c[0]++; return 0; }
    if (b == 't') { p += 4; c[1]++; return 0; }
    if (b == 'f') { p += 5; c[2]++; return 0; }
    int neg = 0;
    if (b == '-') { neg = 1; p++; }
    long long v = 0;
    while (p < n && s[p] >= '0' && s[p] <= '9') { v = v * 10 + (s[p] - '0'); p++; }
    return neg ? -v : v;
}
int main(void) {
    char b[256];
    long long x = 5;
    s = malloc(cap);
    junta("[", 1);
    for (long long i = 0; i < 300000; i++) {
        x = (x * 1103515245 + 12345) % 2147483648LL;
        if (i > 0) junta(", ", 2);
        junta(b, sprintf(b, "{\"id\": %lld, \"nome\": \"%c%c%c\", \"valores\": [%lld, %lld, %lld], \"ativo\": %s}", i,
                         (int)(97 + x % 26), (int)(97 + (x / 26) % 26), (int)(97 + (x / 676) % 26), x % 1000, -(x % 777), x % 13,
                         x % 3 == 0 ? "true" : "false"));
    }
    junta("]", 1);
    long long total = valor();
    printf("%zu %lld %lld %lld %lld\n", n, total, c[0], c[1], c[2]);
    return 0;
}
