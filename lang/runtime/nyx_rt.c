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

/* Imprime como Python: o menor texto que representa o número exatamente,
 * e sempre com ".0" quando o valor é inteiro (1.0 em vez de 1). */
void nyx_print_f64(double v) {
    if (isnan(v)) { fputs("nan", stdout); return; }
    if (isinf(v)) { fputs(v > 0 ? "inf" : "-inf", stdout); return; }
    char buf[64];
    for (int prec = 1; prec <= 17; prec++) {
        snprintf(buf, sizeof buf, "%.*g", prec, v);
        double back = strtod(buf, NULL);
        if (back == v) break;
    }
    fputs(buf, stdout);
    if (!strpbrk(buf, ".eEn")) fputs(".0", stdout);
}

void nyx_print_bool(_Bool v) { fputs(v ? "true" : "false", stdout); }

void nyx_print_str(const char *s) { fputs(s, stdout); }

void nyx_print_sep(void) { putchar(' '); }

void nyx_print_end(void) { putchar('\n'); }
