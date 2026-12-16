/*
 * Runtime mínimo da Nyx v0: funções de saída usadas pelo código gerado.
 * Nas próximas versões será reescrito na própria Nyx.
 */
#include <stdio.h>
#include <stdint.h>
#include <math.h>
#include <string.h>
#include <stdlib.h>

void nyx_print_i64(int64_t v) { printf("%lld", (long long)v); }

/* Imprime como o repr do Python:
 * 1. acha o menor número de dígitos que, lido de volta, dá exatamente v;
 * 2. com expoente de -4 a 15, escreve sem notação científica e com pelo menos
 *    uma casa (10.0, 0.25, 0.30000000000000004);
 * 3. fora disso, usa notação científica (1e+16, 1.5e-05). */
void nyx_print_f64(double v) {
    if (isnan(v)) { fputs("nan", stdout); return; }
    if (isinf(v)) { fputs(v > 0 ? "inf" : "-inf", stdout); return; }
    char buf[64];
    int digits = 1;
    for (; digits < 17; digits++) {
        snprintf(buf, sizeof buf, "%.*e", digits - 1, v);
        if (strtod(buf, NULL) == v) break;
    }
    snprintf(buf, sizeof buf, "%.*e", digits - 1, v);
    int exp = atoi(strchr(buf, 'e') + 1);
    if (exp >= -4 && exp < 16) {
        int decimals = digits - 1 - exp;
        if (decimals < 1) decimals = 1;
        snprintf(buf, sizeof buf, "%.*f", decimals, v);
    }
    fputs(buf, stdout);
}

void nyx_print_bool(_Bool v) { fputs(v ? "true" : "false", stdout); }

void nyx_print_str(const char *s) { fputs(s, stdout); }

void nyx_print_sep(void) { putchar(' '); }

void nyx_print_end(void) { putchar('\n'); }
