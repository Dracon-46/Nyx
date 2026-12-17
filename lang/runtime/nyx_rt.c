/*
 * Runtime mínimo da Nyx v0: funções usadas pelo código gerado.
 * Nas próximas versões será reescrito na própria Nyx.
 *
 * Um texto (str) é um par { endereço, tamanho em bytes }, igual ao NyxStr
 * abaixo e ao tipo %nyx.str do LLVM IR. Os bytes são UTF-8 e não terminam em
 * \0. As funções daqui recebem o endereço e o tamanho separados e devolvem
 * texto escrevendo em *out, para não depender de como cada sistema passa
 * structs entre funções (no Windows, um par de 16 bytes vai por referência).
 *
 * Uma lista (list[T]) é um endereço para um NyxList, igual ao %nyx.list do
 * IR: os itens ficam lado a lado em `dados`, cada um com o tamanho do tipo T.
 * O código gerado lê e escreve os itens direto; aqui só ficam criar e crescer.
 *
 * Na v0, a memória dos textos e listas novos não é liberada.
 */
#include <ctype.h>
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    const char *p;
    int64_t n;
} NyxStr;

typedef struct {
    char *dados;
    int64_t tamanho;    /* quantos itens a lista tem */
    int64_t capacidade; /* quantos itens cabem em `dados` sem crescer */
} NyxList;

/* ---------- erros em tempo de execução ---------- */

/* Mostra "erro na linha L: mensagem" e encerra o programa com código 1. */
_Noreturn static void nyx_falha(int64_t linha, const char *fmt, ...) {
    va_list args;
    fflush(stdout);
    fprintf(stderr, "erro na linha %lld: ", (long long)linha);
    va_start(args, fmt);
    vfprintf(stderr, fmt, args);
    va_end(args);
    fputc('\n', stderr);
    exit(1);
}

void nyx_erro_indice(int64_t i, int64_t n, int64_t linha) {
    nyx_falha(linha, "índice %lld fora do texto de tamanho %lld", (long long)i, (long long)n);
}

void nyx_erro_indice_lista(int64_t i, int64_t n, int64_t linha) {
    nyx_falha(linha, "índice %lld fora da lista de tamanho %lld", (long long)i, (long long)n);
}

void nyx_erro_pop_vazia(int64_t linha) {
    nyx_falha(linha, "pop() numa lista vazia");
}

static void *aloca(size_t n) {
    void *p = malloc(n ? n : 1);
    if (!p) {
        fputs("erro: memória esgotada\n", stderr);
        exit(1);
    }
    return p;
}

/* ---------- listas ---------- */

/* Lista nova com n itens (o código gerado preenche os itens depois). */
NyxList *nyx_list_new(int64_t tam_item, int64_t n) {
    NyxList *l = aloca(sizeof(NyxList));
    l->capacidade = n < 4 ? 4 : n;
    l->tamanho = n;
    l->dados = aloca((size_t)(l->capacidade * tam_item));
    return l;
}

/* Lista cheia: dobra a capacidade. Dobrar faz cada append custar, na média,
 * uma cópia de item só, por mais que a lista cresça. */
void nyx_list_grow(NyxList *l, int64_t tam_item) {
    int64_t nova = l->capacidade * 2;
    char *dados = realloc(l->dados, (size_t)(nova * tam_item));
    if (!dados) {
        fputs("erro: memória esgotada\n", stderr);
        exit(1);
    }
    l->dados = dados;
    l->capacidade = nova;
}

/* ---------- impressão ---------- */

/* Escreve v em buf como o repr do Python e devolve o tamanho:
 * 1. acha o menor número de dígitos que, lido de volta, dá exatamente v;
 * 2. com expoente de -4 a 15, escreve sem notação científica e com pelo menos
 *    uma casa (10.0, 0.25, 0.30000000000000004);
 * 3. fora disso, usa notação científica (1e+16, 1.5e-05). */
static int formata_f64(double v, char *buf, size_t tam) {
    if (isnan(v)) return snprintf(buf, tam, "nan");
    if (isinf(v)) return snprintf(buf, tam, v > 0 ? "inf" : "-inf");
    int digits = 1;
    for (; digits < 17; digits++) {
        snprintf(buf, tam, "%.*e", digits - 1, v);
        if (strtod(buf, NULL) == v) break;
    }
    int n = snprintf(buf, tam, "%.*e", digits - 1, v);
    int exp = atoi(strchr(buf, 'e') + 1);
    if (exp >= -4 && exp < 16) {
        int decimals = digits - 1 - exp;
        if (decimals < 1) decimals = 1;
        n = snprintf(buf, tam, "%.*f", decimals, v);
    }
    return n;
}

void nyx_print_i64(int64_t v) { printf("%lld", (long long)v); }

void nyx_print_f64(double v) {
    char buf[64];
    formata_f64(v, buf, sizeof buf);
    fputs(buf, stdout);
}

void nyx_print_bool(_Bool v) { fputs(v ? "true" : "false", stdout); }

void nyx_print_str(const char *p, int64_t n) { fwrite(p, 1, (size_t)n, stdout); }

void nyx_print_sep(void) { putchar(' '); }

void nyx_print_end(void) { putchar('\n'); }

void nyx_print_abre(void) { putchar('['); }

void nyx_print_fecha(void) { putchar(']'); }

void nyx_print_virgula(void) { fputs(", ", stdout); }

/* Texto dentro de uma lista, como o Python mostra: entre aspas simples (ou
 * duplas, se o texto tiver ' e não tiver "), com \\, \n, \t... escapados. */
void nyx_print_repr_str(const char *p, int64_t n) {
    /* n > 0: memchr com endereço nulo (texto vazio) não é permitido em C */
    char aspa = (n > 0 && memchr(p, '\'', (size_t)n) && !memchr(p, '"', (size_t)n)) ? '"' : '\'';
    putchar(aspa);
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)p[i];
        if (c == '\\' || c == (unsigned char)aspa) {
            putchar('\\');
            putchar(c);
        } else if (c == '\n') {
            fputs("\\n", stdout);
        } else if (c == '\r') {
            fputs("\\r", stdout);
        } else if (c == '\t') {
            fputs("\\t", stdout);
        } else if (c < 0x20 || c == 0x7f) {
            printf("\\x%02x", c);
        } else {
            putchar(c); /* inclui os bytes de letras acentuadas (UTF-8) */
        }
    }
    putchar(aspa);
}

/* ---------- conversões para texto: str(x) ---------- */

/* Copia n bytes para memória nova e devolve o texto. */
static NyxStr copia(const char *buf, size_t n) {
    char *p = malloc(n ? n : 1);
    memcpy(p, buf, n);
    NyxStr s = {p, (int64_t)n};
    return s;
}

void nyx_str_from_i64(int64_t v, NyxStr *out) {
    char buf[32];
    int n = snprintf(buf, sizeof buf, "%lld", (long long)v);
    *out = copia(buf, (size_t)n);
}

void nyx_str_from_f64(double v, NyxStr *out) {
    char buf[64];
    int n = formata_f64(v, buf, sizeof buf);
    *out = copia(buf, (size_t)n);
}

void nyx_str_from_bool(_Bool v, NyxStr *out) {
    out->p = v ? "true" : "false";
    out->n = v ? 4 : 5;
}

/* ---------- conversões de texto: int(s), float(s) ---------- */

static int eh_espaco(char c) { return isspace((unsigned char)c); }
static int eh_digito(char c) { return c >= '0' && c <= '9'; }

/* Aceita espaços em volta, um sinal e dígitos: "  -42 ". */
int64_t nyx_str_to_i64(const char *p, int64_t n, int64_t linha) {
    int64_t i = 0;
    while (i < n && eh_espaco(p[i])) i++;
    int negativo = 0;
    if (i < n && (p[i] == '+' || p[i] == '-')) {
        negativo = p[i] == '-';
        i++;
    }
    if (i >= n || !eh_digito(p[i]))
        nyx_falha(linha, "int() não conseguiu converter \"%.*s\"", (int)n, p);
    /* O menor int (-9223372036854775808) tem um a mais que o maior. */
    uint64_t limite = negativo ? (uint64_t)INT64_MAX + 1 : (uint64_t)INT64_MAX;
    uint64_t v = 0;
    while (i < n && eh_digito(p[i])) {
        uint64_t d = (uint64_t)(p[i] - '0');
        if (v > (limite - d) / 10)
            nyx_falha(linha, "número grande demais para int: \"%.*s\"", (int)n, p);
        v = v * 10 + d;
        i++;
    }
    while (i < n && eh_espaco(p[i])) i++;
    if (i != n)
        nyx_falha(linha, "int() não conseguiu converter \"%.*s\"", (int)n, p);
    return negativo ? (int64_t)(0 - v) : (int64_t)v;
}

double nyx_str_to_f64(const char *p, int64_t n, int64_t linha) {
    /* strtod precisa de \0 no fim, que os textos da Nyx não têm. */
    char *buf = malloc((size_t)n + 1);
    memcpy(buf, p, (size_t)n);
    buf[n] = '\0';
    char *fim;
    double v = strtod(buf, &fim);
    int ok = fim != buf;
    while (*fim && eh_espaco(*fim)) fim++;
    ok = ok && *fim == '\0';
    free(buf);
    if (!ok)
        nyx_falha(linha, "float() não conseguiu converter \"%.*s\"", (int)n, p);
    return v;
}

/* ---------- caractere <-> código: ord(s), chr(n) ---------- */

/* Código Unicode do único caractere de s (que pode ocupar de 1 a 4 bytes). */
int64_t nyx_ord(const char *p, int64_t n, int64_t linha) {
    const unsigned char *s = (const unsigned char *)p;
    if (n == 0) nyx_falha(linha, "ord() recebeu um texto vazio");
    int64_t cp, tam;
    if (s[0] < 0x80) { cp = s[0]; tam = 1; }
    else if ((s[0] & 0xE0) == 0xC0) { cp = s[0] & 0x1F; tam = 2; }
    else if ((s[0] & 0xF0) == 0xE0) { cp = s[0] & 0x0F; tam = 3; }
    else if ((s[0] & 0xF8) == 0xF0) { cp = s[0] & 0x07; tam = 4; }
    else nyx_falha(linha, "ord() recebeu um byte que não começa um caractere UTF-8");
    if (n != tam)
        nyx_falha(linha, "ord() precisa de exatamente um caractere; recebeu \"%.*s\"", (int)n, p);
    for (int64_t i = 1; i < tam; i++) {
        if ((s[i] & 0xC0) != 0x80)
            nyx_falha(linha, "ord() recebeu um texto que não é UTF-8 válido");
        cp = (cp << 6) | (s[i] & 0x3F);
    }
    return cp;
}

/* Texto com o caractere de código cp, em UTF-8. */
void nyx_chr(int64_t cp, int64_t linha, NyxStr *out) {
    if (cp < 0 || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF))
        nyx_falha(linha, "chr() recebeu %lld, que não é um caractere Unicode", (long long)cp);
    char buf[4];
    size_t n;
    if (cp < 0x80) {
        buf[0] = (char)cp;
        n = 1;
    } else if (cp < 0x800) {
        buf[0] = (char)(0xC0 | (cp >> 6));
        buf[1] = (char)(0x80 | (cp & 0x3F));
        n = 2;
    } else if (cp < 0x10000) {
        buf[0] = (char)(0xE0 | (cp >> 12));
        buf[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        buf[2] = (char)(0x80 | (cp & 0x3F));
        n = 3;
    } else {
        buf[0] = (char)(0xF0 | (cp >> 18));
        buf[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
        buf[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
        buf[3] = (char)(0x80 | (cp & 0x3F));
        n = 4;
    }
    *out = copia(buf, n);
}
