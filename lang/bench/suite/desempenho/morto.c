#include <stdio.h>
#include <stdbool.h>
static void registra(long long i) { printf("nunca %lld\n", i); }
int main(void) {
    bool depurar = false;
    long long s = 0;
    for (long long i = 0; i < 300000000; i++) {
        long long nada = i * 3 + 7;
        long long outra = nada * 2;
        (void)outra;
        if (depurar) registra(i);
        if (i < 0) s -= 1000;
        s += i & 7;
    }
    printf("%lld\n", s);
    return 0;
}
