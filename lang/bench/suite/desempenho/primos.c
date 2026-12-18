#include <stdio.h>
#include <stdbool.h>
static bool eh_primo(long long n) {
    if (n < 2) return false;
    if (n % 2 == 0) return n == 2;
    for (long long d = 3; d * d <= n; d += 2) if (n % d == 0) return false;
    return true;
}
int main(void) {
    long long c = 0;
    for (long long n = 0; n < 2000000; n++) if (eh_primo(n)) c++;
    printf("%lld\n", c);
    return 0;
}
