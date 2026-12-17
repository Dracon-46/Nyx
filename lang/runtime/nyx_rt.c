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
 * Um dicionário (dict[K, V]) é um endereço para um NyxDict: as entradas ficam
 * em ordem de inserção (como no Python) e uma tabela de índices aponta para
 * elas pelo hash da chave. As chaves são int ou str.
 *
 * Na v0, a memória dos textos, listas e dicionários novos não é liberada.
 */
/* No Windows, o C da Microsoft chama fopen de inseguro e sugere fopen_s, que
 * só existe lá. fopen é o padrão do C e é usado com cuidado aqui. */
#define WIN32_LEAN_AND_MEAN
#define _CRT_SECURE_NO_WARNINGS
#include <ctype.h>
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#include <shellapi.h>
#else
#include <sys/wait.h>
#endif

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
/* Igual a LINES_PER_FILE em loader.rs. */
#define NYX_LINHAS_POR_ARQUIVO 1000000

/* Nomes dos arquivos do programa, definidos pelo código gerado. */
extern const char *const nyx_arquivos[];

_Noreturn static void nyx_falha(int64_t linha, const char *fmt, ...) {
    va_list args;
    fflush(stdout);
    /* Linhas de arquivos importados vêm somadas a k * NYX_LINHAS_POR_ARQUIVO,
     * em que k é o número do arquivo (veja loader.rs). */
    int64_t k = linha / NYX_LINHAS_POR_ARQUIVO;
    if (k == 0)
        fprintf(stderr, "erro na linha %lld: ", (long long)linha);
    else
        fprintf(stderr, "erro em %s, linha %lld: ", nyx_arquivos[k],
                (long long)(linha % NYX_LINHAS_POR_ARQUIVO));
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

void nyx_erro_range_passo(int64_t linha) {
    nyx_falha(linha, "range() com passo 0 nunca termina");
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

/* ---------- dicionários ---------- */

/* O código gerado lê `tamanho` direto (primeiro campo), para len(d). */
typedef struct {
    int64_t tamanho;     /* quantas chaves */
    int64_t chave_texto; /* 1: chaves str; 0: chaves int */
    int64_t tam_valor;   /* bytes de cada valor */
    int64_t tam_entrada; /* bytes de cada entrada: chave, hash e valor */
    int64_t cap;         /* quantas entradas cabem em `entradas` */
    char *entradas;
    int64_t *indices; /* posição da entrada, ou -1 (vazio) */
    int64_t mascara;  /* tamanho de `indices` menos 1 (potência de 2) */
} NyxDict;

/* Cada entrada: a chave (16 bytes: um int ou um texto), o hash e o valor. */
#define D_CHAVE 0
#define D_HASH 16
#define D_VALOR 24

static uint64_t hash_int(int64_t k) {
    /* splitmix64: espalha os bits, para chaves 1, 2, 3... não colidirem */
    uint64_t x = (uint64_t)k + 0x9E3779B97F4A7C15ull;
    x = (x ^ (x >> 30)) * 0xBF58476D1CE4E5B9ull;
    x = (x ^ (x >> 27)) * 0x94D049BB133111EBull;
    return x ^ (x >> 31);
}

static uint64_t hash_texto(const char *p, int64_t n) {
    /* FNV-1a */
    uint64_t h = 0xCBF29CE484222325ull;
    for (int64_t i = 0; i < n; i++) {
        h ^= (unsigned char)p[i];
        h *= 0x100000001B3ull;
    }
    return h;
}

static char *entrada(NyxDict *d, int64_t i) { return d->entradas + i * d->tam_entrada; }

NyxDict *nyx_dict_new(int64_t chave_texto, int64_t tam_valor) {
    NyxDict *d = aloca(sizeof(NyxDict));
    d->tamanho = 0;
    d->chave_texto = chave_texto;
    d->tam_valor = tam_valor;
    d->tam_entrada = D_VALOR + ((tam_valor + 7) / 8) * 8;
    d->cap = 8;
    d->entradas = aloca((size_t)(d->cap * d->tam_entrada));
    d->mascara = 15;
    d->indices = aloca(16 * sizeof(int64_t));
    memset(d->indices, 0xFF, 16 * sizeof(int64_t)); /* tudo -1 */
    return d;
}

/* Lugar da chave na tabela de índices: o dela, ou o vazio onde ela entraria.
 * Sondagem linear: se o lugar está ocupado por outra chave, tenta o próximo. */
static int64_t procura(NyxDict *d, uint64_t h, int64_t k, const char *p, int64_t n) {
    for (uint64_t j = h & (uint64_t)d->mascara;; j = (j + 1) & (uint64_t)d->mascara) {
        int64_t i = d->indices[j];
        if (i < 0) return (int64_t)j;
        char *e = entrada(d, i);
        if (*(uint64_t *)(e + D_HASH) != h) continue;
        if (d->chave_texto) {
            NyxStr *c = (NyxStr *)(e + D_CHAVE);
            if (c->n == n && (n == 0 || memcmp(c->p, p, (size_t)n) == 0)) return (int64_t)j;
        } else if (*(int64_t *)(e + D_CHAVE) == k) {
            return (int64_t)j;
        }
    }
}

/* Tabela de índices mais de 2/3 cheia: dobra e reposiciona todo mundo. */
static void reindexa(NyxDict *d) {
    int64_t tam = (d->mascara + 1) * 2;
    free(d->indices);
    d->indices = aloca((size_t)tam * sizeof(int64_t));
    memset(d->indices, 0xFF, (size_t)tam * sizeof(int64_t));
    d->mascara = tam - 1;
    for (int64_t i = 0; i < d->tamanho; i++) {
        uint64_t h = *(uint64_t *)(entrada(d, i) + D_HASH);
        uint64_t j = h & (uint64_t)d->mascara;
        while (d->indices[j] >= 0) j = (j + 1) & (uint64_t)d->mascara;
        d->indices[j] = i;
    }
}

/* Endereço do valor da chave; se ela não existe e `cria`, cria com valor
 * zerado. Sem `cria`, devolve NULL quando não acha. */
static void *lugar(NyxDict *d, int64_t k, const char *p, int64_t n, int cria) {
    uint64_t h = d->chave_texto ? hash_texto(p, n) : hash_int(k);
    int64_t j = procura(d, h, k, p, n);
    if (d->indices[j] >= 0) return entrada(d, d->indices[j]) + D_VALOR;
    if (!cria) return NULL;
    if (d->tamanho == d->cap) {
        d->cap *= 2;
        d->entradas = realloc(d->entradas, (size_t)(d->cap * d->tam_entrada));
        if (!d->entradas) {
            fputs("erro: memória esgotada\n", stderr);
            exit(1);
        }
    }
    int64_t i = d->tamanho++;
    char *e = entrada(d, i);
    memset(e, 0, (size_t)d->tam_entrada);
    if (d->chave_texto) {
        NyxStr c = {p, n};
        memcpy(e + D_CHAVE, &c, sizeof c);
    } else {
        memcpy(e + D_CHAVE, &k, sizeof k);
    }
    memcpy(e + D_HASH, &h, sizeof h);
    d->indices[j] = i;
    if (d->tamanho * 3 > (d->mascara + 1) * 2) reindexa(d);
    return e + D_VALOR;
}

/* d[k] = v: endereço onde guardar o valor (cria a chave se precisar). */
void *nyx_dict_put_int(NyxDict *d, int64_t k) { return lugar(d, k, NULL, 0, 1); }
void *nyx_dict_put_str(NyxDict *d, const char *p, int64_t n) { return lugar(d, 0, p, n, 1); }

/* k in d e d.get(k, padrão): endereço do valor, ou NULL. */
void *nyx_dict_find_int(NyxDict *d, int64_t k) { return lugar(d, k, NULL, 0, 0); }
void *nyx_dict_find_str(NyxDict *d, const char *p, int64_t n) { return lugar(d, 0, p, n, 0); }

/* d[k]: endereço do valor; chave que não existe para o programa. */
void *nyx_dict_get_int(NyxDict *d, int64_t k, int64_t linha) {
    void *v = lugar(d, k, NULL, 0, 0);
    if (!v) nyx_falha(linha, "a chave %lld não existe no dicionário", (long long)k);
    return v;
}

void *nyx_dict_get_str(NyxDict *d, const char *p, int64_t n, int64_t linha) {
    void *v = lugar(d, 0, p, n, 0);
    if (!v) nyx_falha(linha, "a chave \"%.*s\" não existe no dicionário", (int)n, p);
    return v;
}

/* Endereços da chave e do valor da entrada i (para imprimir). */
void *nyx_dict_key_at(NyxDict *d, int64_t i) { return entrada(d, i) + D_CHAVE; }
void *nyx_dict_value_at(NyxDict *d, int64_t i) { return entrada(d, i) + D_VALOR; }

/* d.keys() e d.values(): listas novas, na ordem de inserção. */
NyxList *nyx_dict_keys(NyxDict *d) {
    int64_t tam = d->chave_texto ? 16 : 8;
    NyxList *l = nyx_list_new(tam, d->tamanho);
    for (int64_t i = 0; i < d->tamanho; i++)
        memcpy(l->dados + i * tam, entrada(d, i) + D_CHAVE, (size_t)tam);
    return l;
}

NyxList *nyx_dict_values(NyxDict *d) {
    NyxList *l = nyx_list_new(d->tam_valor, d->tamanho);
    for (int64_t i = 0; i < d->tamanho; i++)
        memcpy(l->dados + i * d->tam_valor, entrada(d, i) + D_VALOR, (size_t)d->tam_valor);
    return l;
}

/* "ab" in texto */
_Bool nyx_str_contains(const char *p, int64_t n, const char *q, int64_t m) {
    if (m == 0) return 1;
    for (int64_t i = 0; i + m <= n; i++)
        if (p[i] == q[0] && memcmp(p + i, q, (size_t)m) == 0) return 1;
    return 0;
}

/* ---------- programa, arquivos e comandos ---------- */

static int nyx_argc;
static char **nyx_argv;

#ifdef _WIN32
/* O Windows guarda textos do sistema em UTF-16 ("largos"). A Nyx usa UTF-8,
 * então argumentos, caminhos e comandos são convertidos nos dois sentidos. */
static wchar_t *para_largo(const char *s) {
    int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, NULL, 0);
    wchar_t *w = aloca((size_t)n * sizeof(wchar_t));
    MultiByteToWideChar(CP_UTF8, 0, s, -1, w, n);
    return w;
}

static char *para_utf8(const wchar_t *w) {
    int n = WideCharToMultiByte(CP_UTF8, 0, w, -1, NULL, 0, NULL, NULL);
    char *s = aloca((size_t)n);
    WideCharToMultiByte(CP_UTF8, 0, w, -1, s, n, NULL, NULL);
    return s;
}
#endif

/* Chamada no começo do main gerado, para args() achar os argumentos. */
void nyx_init(int argc, char **argv) {
    nyx_argc = argc;
    nyx_argv = argv;
#ifdef _WIN32
    /* o argv do C no Windows não vem em UTF-8; pega a versão UTF-16 */
    int n;
    wchar_t **largos = CommandLineToArgvW(GetCommandLineW(), &n);
    if (largos) {
        nyx_argc = n;
        nyx_argv = aloca((size_t)n * sizeof(char *));
        for (int i = 0; i < n; i++) nyx_argv[i] = para_utf8(largos[i]);
        LocalFree(largos);
    }
#endif
}

/* fopen e system com caminhos e comandos em UTF-8, em qualquer sistema. */
static FILE *abre(const char *caminho, const char *modo) {
#ifdef _WIN32
    wchar_t *c = para_largo(caminho), *m = para_largo(modo);
    FILE *f = _wfopen(c, m);
    free(c);
    free(m);
    return f;
#else
    return fopen(caminho, modo);
#endif
}

static int roda(const char *cmd) {
#ifdef _WIN32
    wchar_t *c = para_largo(cmd);
    int r = _wsystem(c);
    free(c);
    return r;
#else
    int r = system(cmd);
    /* no Linux e no macOS, system() junta o código com outras informações */
    if (r != -1 && WIFEXITED(r)) r = WEXITSTATUS(r);
    return r;
#endif
}

/* args(): os argumentos da linha de comando, sem o nome do programa. Os
 * textos apontam direto para a memória do sistema (não copia). */
NyxList *nyx_args(void) {
    int64_t n = nyx_argc > 1 ? nyx_argc - 1 : 0;
    NyxList *l = nyx_list_new(sizeof(NyxStr), n);
    for (int64_t i = 0; i < n; i++) {
        NyxStr s = {nyx_argv[i + 1], (int64_t)strlen(nyx_argv[i + 1])};
        memcpy(l->dados + i * (int64_t)sizeof(NyxStr), &s, sizeof s);
    }
    return l;
}

/* Texto da Nyx -> texto do C (com \0 no fim), para fopen e system. */
static char *texto_c(const char *p, int64_t n) {
    char *c = aloca((size_t)n + 1);
    if (n) memcpy(c, p, (size_t)n);
    c[n] = 0;
    return c;
}

/* read_file(caminho): o arquivo inteiro, como texto. */
void nyx_read_file(const char *p, int64_t n, int64_t linha, NyxStr *out) {
    char *caminho = texto_c(p, n);
    FILE *f = abre(caminho, "rb");
    if (!f) nyx_falha(linha, "não consegui abrir o arquivo '%s'", caminho);
    size_t cap = 4096, tam = 0;
    char *buf = aloca(cap);
    for (;;) {
        size_t lidos = fread(buf + tam, 1, cap - tam, f);
        tam += lidos;
        if (tam < cap) break;
        cap *= 2;
        buf = realloc(buf, cap);
        if (!buf) nyx_falha(linha, "memória esgotada lendo '%s'", caminho);
    }
    if (ferror(f)) nyx_falha(linha, "erro lendo o arquivo '%s'", caminho);
    fclose(f);
    free(caminho);
    out->p = buf;
    out->n = (int64_t)tam;
}

/* write_file(caminho, texto): cria ou substitui o arquivo. */
void nyx_write_file(const char *p, int64_t n, const char *q, int64_t m, int64_t linha) {
    char *caminho = texto_c(p, n);
    FILE *f = abre(caminho, "wb");
    if (!f) nyx_falha(linha, "não consegui criar o arquivo '%s'", caminho);
    if (fwrite(q, 1, (size_t)m, f) != (size_t)m || fclose(f) != 0)
        nyx_falha(linha, "erro gravando o arquivo '%s'", caminho);
    free(caminho);
}

/* exit(código) */
_Noreturn void nyx_exit(int64_t codigo) {
    fflush(stdout);
    exit((int)codigo);
}

/* run(comando): roda no terminal do sistema e devolve o código de saída. */
int64_t nyx_run(const char *p, int64_t n) {
    char *cmd = texto_c(p, n);
    fflush(stdout); /* o que já foi impresso sai antes da saída do comando */
    int r = roda(cmd);
    free(cmd);
    return r;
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

void nyx_print_abre_chave(void) { putchar('{'); }

void nyx_print_fecha_chave(void) { putchar('}'); }

void nyx_print_dois_pontos(void) { fputs(": ", stdout); }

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
