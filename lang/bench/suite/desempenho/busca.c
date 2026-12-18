#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
    long long n = 2000000, x = 7, tam = 0;
    char *t = malloc(n * 4 + 1);
    for (long long i = 0; i < n; i++) {
        x = (x * 1103515245 + 12345) % 2147483648LL;
        t[tam++] = 97 + x % 26; t[tam++] = 97 + (x / 26) % 26; t[tam++] = 97 + (x / 676) % 26; t[tam++] = ' ';
    }
    t[tam] = 0;
    long long achou = 0;
    for (int i = 0; i < 300; i++) {
        x = (x * 1103515245 + 12345) % 2147483648LL;
        char ag[6] = {97 + x % 26, 97 + (x / 26) % 26, ' ', 97 + (x / 676) % 26, 97 + (x / 17576) % 26, 0};
        if (strstr(t, ag)) achou++;
    }
    printf("%lld %lld\n", tam, achou);
    return 0;
}
