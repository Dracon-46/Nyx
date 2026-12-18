#include <stdio.h>
#include <stdlib.h>
typedef struct { long long x, y; } Ponto;
static Ponto *novo(long long x, long long y) { Ponto *p = malloc(sizeof *p); p->x = x; p->y = y; return p; }
int main(void) {
    Ponto *anel[1000];
    for (int i = 0; i < 1000; i++) anel[i] = novo(0, 0);
    long long s = 0;
    for (long long i = 0; i < 10000000; i++) {
        Ponto *q = anel[i % 1000];
        s += q->x - q->y;
        free(q);
        anel[i % 1000] = novo(i, i % 7);
    }
    printf("%lld\n", s);
    return 0;
}
