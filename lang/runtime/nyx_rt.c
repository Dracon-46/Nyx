/*
 * Runtime mínimo da Nyx v0: funções usadas pelo código gerado.
 * Nas próximas versões será reescrito na própria Nyx.
 *
 * Um texto (str) é um par de 8 + 8 bytes, igual ao NyxStr abaixo e ao tipo
 * %nyx.str do LLVM IR, em uma de duas formas:
 * - curta, para textos de 1 a 8 bytes: os próprios bytes no lugar do
 *   endereço (o byte i nos bits 8i a 8i+7, e zeros depois do fim), e o
 *   tamanho com o bit de cima ligado (TEXTO_CURTO). Não usa memória nenhuma.
 * - longa, para o texto vazio e os de mais de 8 bytes: { endereço, tamanho }.
 *   O vazio é {qualquer endereço, 0}: memória zerada é um texto vazio.
 * Todo texto de 1 a 8 bytes está SEMPRE na forma curta (quem cria texto aqui
 * usa `canonico`); por isso dois textos são iguais exatamente quando têm o
 * mesmo segundo campo e, na forma curta, o mesmo primeiro campo.
 * Os bytes são UTF-8 e não terminam em \0. Quase todas as funções daqui
 * recebem os bytes já abertos (endereço e tamanho; o código gerado copia um
 * texto curto para a pilha antes) e devolvem texto escrevendo em *out, para
 * não depender de como cada sistema passa structs entre funções (no Windows,
 * um par de 16 bytes vai por referência). As de dicionário recebem os dois
 * campos crus, porque guardam a chave.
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
 *
 * Segurança: toda memória pedida é conferida (falta de memória encerra o
 * programa com uma mensagem), todo tamanho é conferido contra estouro antes
 * de virar bytes, textos do programa que aparecem em mensagens de erro são
 * mostrados com os caracteres de controle escapados, e os dicionários usam
 * um hash com chave secreta sorteada a cada execução.
 */
/* No Windows, o C da Microsoft chama fopen de inseguro e sugere fopen_s, que
 * só existe lá. fopen é o padrão do C e é usado com cuidado aqui. */
#define WIN32_LEAN_AND_MEAN
#define _CRT_SECURE_NO_WARNINGS
/* rand_s, o gerador de números aleatórios do sistema no Windows */
#define _CRT_RAND_S
#include <ctype.h>
#include <math.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <signal.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>
#endif

typedef struct {
    const char *p;
    int64_t n;
} NyxStr;

/* Bit de cima do tamanho: texto na forma curta (veja o começo do arquivo). */
#define TEXTO_CURTO ((int64_t)((uint64_t)1 << 63))
#define TEXTO_TAMANHO(n) ((n) & INT64_MAX)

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

/* Texto do programa dentro de uma mensagem de erro: no máximo 80 bytes, com os
 * caracteres de controle escritos com barra. Assim um texto vindo de fora (um
 * arquivo, um argumento) não consegue mandar comandos para o terminal
 * (sequências de escape) nem esconder ou falsificar a mensagem. */
/* Escreve o byte c como \xNN em buf a partir de j; devolve o novo j. */
static size_t hex(char *buf, size_t j, unsigned char c) {
    static const char dig[] = "0123456789abcdef";
    buf[j++] = '\\';
    buf[j++] = 'x';
    buf[j++] = dig[c >> 4];
    buf[j++] = dig[c & 15];
    return j;
}

static const char *mostra(const char *p, int64_t n) {
    /* pior caso: 80 bytes de controle, 4 caracteres cada, mais "..." e \0 */
    static char buf[80 * 4 + 4];
    int64_t limite = n > 80 ? 80 : n;
    size_t j = 0;
    for (int64_t i = 0; i < limite; i++) {
        unsigned char c = (unsigned char)p[i];
        /* U+0080 a U+009F (C2 80 a C2 9F em UTF-8) também são controles */
        int c1 = c == 0xC2 && i + 1 < limite && ((unsigned char)p[i + 1] & 0xE0) == 0x80;
        if (c == '\n') {
            buf[j++] = '\\';
            buf[j++] = 'n';
        } else if (c == '\t') {
            buf[j++] = '\\';
            buf[j++] = 't';
        } else if (c == '\r') {
            buf[j++] = '\\';
            buf[j++] = 'r';
        } else if (c == '\\' || c == '"') {
            buf[j++] = '\\';
            buf[j++] = (char)c;
        } else if (c < 0x20 || c == 0x7F) {
            j = hex(buf, j, c);
        } else if (c1) {
            j = hex(buf, j, c);
            j = hex(buf, j, (unsigned char)p[++i]);
        } else {
            buf[j++] = (char)c;
        }
    }
    if (n > limite) {
        memcpy(buf + j, "...", 3);
        j += 3;
    }
    buf[j] = 0;
    return buf;
}

_Noreturn static void memoria_esgotada(void) {
    fflush(stdout);
    fputs("erro: memória esgotada\n", stderr);
    exit(1);
}

/* n itens de `tam` bytes, em bytes; conta que estoura é falta de memória. */
static size_t bytes(int64_t n, int64_t tam) {
    if (n < 0 || tam < 0 || (tam > 0 && n > INT64_MAX / tam)) memoria_esgotada();
    return (size_t)(n * tam);
}

void nyx_erro_estouro(int64_t linha) {
    nyx_falha(linha, "estouro de int: o resultado não cabe em 64 bits "
                     "(de -9223372036854775808 a 9223372036854775807)");
}

void nyx_erro_divisao_zero(int64_t linha) { nyx_falha(linha, "divisão por zero"); }

void nyx_erro_deslocamento(int64_t n, int64_t linha) {
    nyx_falha(linha, "deslocamento de %lld bits; use de 0 a 63 (o int tem 64 bits)", (long long)n);
}

static int formata_f64(double v, char *buf, size_t tam);

void nyx_erro_float_int(double v, int64_t linha) {
    char buf[64];
    formata_f64(v, buf, sizeof buf);
    nyx_falha(linha, "int() recebeu %s, que não cabe em int", buf);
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
    if (!p) memoria_esgotada();
    return p;
}

/* Memória que o programa nunca devolve (textos novos, structs, variantes):
 * em vez de um malloc por pedaço, sai de blocos de 1 MB, cortados em
 * pedaços de múltiplos de 16 bytes (o alinhamento do malloc). Cortar é só
 * somar um número. Pedaços grandes vão direto para o malloc.
 * Quando a Nyx tiver gerenciamento de memória, isto muda junto. */
#define BLOCO_FIXO ((size_t)1 << 20)
static char *fixa_p, *fixa_fim;

static void *aloca_fixa(size_t n) {
    if (n > BLOCO_FIXO / 4) return aloca(n);
    n = n == 0 ? 16 : (n + 15) & ~(size_t)15;
    if ((size_t)(fixa_fim - fixa_p) < n) {
        fixa_p = aloca(BLOCO_FIXO);
        fixa_fim = fixa_p + BLOCO_FIXO;
    }
    void *r = fixa_p;
    fixa_p += n;
    return r;
}

/* Memória para o código gerado (textos novos, structs, variantes). */
void *nyx_aloca(int64_t n) { return aloca_fixa(bytes(n, 1)); }

/* a + b com textos. Devolve onde ficam os na + nb bytes.
 *
 * Um texto é só (endereço, tamanho) e nunca muda depois de criado. Então,
 * se `a` é exatamente o último texto que esta função montou (mesmo endereço,
 * mesmo tamanho) e o espaço dele ainda tem folga, os bytes de b podem ir logo
 * depois, no mesmo lugar: quem tinha `a` continua vendo os mesmos na bytes,
 * que não mudaram. É o que faz `s += x` num laço custar só os bytes de x, e
 * não uma cópia de s inteiro a cada volta. Quando o espaço acaba, o novo tem
 * o dobro do tamanho. */
/* Copia n bytes (de lugares que não se sobrepõem). Até 16 bytes, com leituras
 * de tamanho fixo (que o compilador faz em uma ou duas instruções), em vez de
 * chamar memcpy, que custa mais que a cópia em pedaços tão pequenos. */
static void copia_bytes(char *dst, const char *src, int64_t n) {
    if (n > 16) {
        memcpy(dst, src, (size_t)n);
    } else if (n >= 8) {
        uint64_t a, b;
        memcpy(&a, src, 8);
        memcpy(&b, src + n - 8, 8);
        memcpy(dst, &a, 8);
        memcpy(dst + n - 8, &b, 8);
    } else if (n >= 4) {
        uint32_t a, b;
        memcpy(&a, src, 4);
        memcpy(&b, src + n - 4, 4);
        memcpy(dst, &a, 4);
        memcpy(dst + n - 4, &b, 4);
    } else if (n > 0) {
        char a = src[0], b = src[n >> 1], c = src[n - 1];
        dst[0] = a;
        dst[n >> 1] = b;
        dst[n - 1] = c;
    }
}

static char *junta_base;
static int64_t junta_usado, junta_cap;

char *nyx_str_junta(const char *pa, int64_t na, const char *pb, int64_t nb) {
    if (na > INT64_MAX - nb) memoria_esgotada();
    int64_t n = na + nb;
    int continua = junta_base != NULL && pa == junta_base && na == junta_usado;
    if (continua && n <= junta_cap) {
        copia_bytes(junta_base + na, pb, nb);
        junta_usado = n;
        return junta_base;
    }
    /* texto que vai crescendo: deixa folga; junção avulsa: tamanho exato,
     * arredondado para os 16 bytes que aloca_fixa já separa de qualquer jeito
     * (assim `a + b + c` com textos curtos usa um pedaço só) */
    int64_t cap = n;
    if (continua) cap = n > INT64_MAX / 2 ? n : (n < 8 ? 16 : n * 2);
    else if (n <= 64) cap = (n + 15) & ~(int64_t)15;
    char *p = aloca_fixa(bytes(cap, 1));
    copia_bytes(p, pa, na);
    copia_bytes(p + na, pb, nb);
    junta_base = p;
    junta_usado = n;
    junta_cap = cap;
    return p;
}

/* ---------- listas ---------- */

/* Uma lista nunca passa de 2^56 itens (a memória de um x86-64 ou ARM64 nem
 * chega a tanto). O código gerado conta com isso: o tamanho lido de uma lista
 * fica sempre em [0, 2^56], então i + 1 depois de um lista[i] que deu certo
 * nunca estoura, e o LLVM tira essa conferência sozinho. */
#define LISTA_MAX ((int64_t)1 << 56)

/* Lista nova com n itens (o código gerado preenche os itens depois). */
NyxList *nyx_list_new(int64_t tam_item, int64_t n) {
    if (n < 0 || n > LISTA_MAX) memoria_esgotada();
    NyxList *l = aloca(sizeof(NyxList));
    l->capacidade = n < 4 ? 4 : n;
    l->tamanho = n;
    l->dados = aloca(bytes(l->capacidade, tam_item));
    return l;
}

/* Lista cheia: dobra a capacidade. Dobrar faz cada append custar, na média,
 * uma cópia de item só, por mais que a lista cresça. */
void nyx_list_grow(NyxList *l, int64_t tam_item) {
    if (l->capacidade >= LISTA_MAX) memoria_esgotada();
    int64_t nova = l->capacidade * 2;
    if (nova > LISTA_MAX) nova = LISTA_MAX;
    char *dados = realloc(l->dados, bytes(nova, tam_item));
    if (!dados) memoria_esgotada();
    l->dados = dados;
    l->capacidade = nova;
}

/* Antes de um laço que faz `extra` appends: garante espaço para todos eles.
 * Devolve 1 se conseguiu; 0 se não (aí o laço normal roda, e cada append
 * cresce a lista como sempre, parando com o erro de memória se for o caso).
 * Cresce para o dobro, ou direto para o que precisa se for mais que isso. */
bool nyx_list_reserva(NyxList *l, int64_t tam_item, int64_t extra) {
    if (extra < 0 || l->tamanho > INT64_MAX - extra) return false;
    int64_t precisa = l->tamanho + extra;
    if (precisa > LISTA_MAX) return false;
    if (precisa <= l->capacidade) return true;
    int64_t nova = l->capacidade * 2;
    if (nova > LISTA_MAX) nova = LISTA_MAX;
    if (nova < precisa) nova = precisa;
    if (tam_item > 0 && nova > INT64_MAX / tam_item) return false;
    char *dados = realloc(l->dados, (size_t)(nova * tam_item));
    if (!dados) return false;
    l->dados = dados;
    l->capacidade = nova;
    return true;
}

/* ---------- dicionários ---------- */

/* Como o dicionário fica na memória (pensado para ler o mínimo de bytes):
 *
 * - `entradas`: chave e valor lado a lado, na ordem de inserção. A chave usa
 *   8 bytes (int) ou 16 (str); o valor vem logo depois. Um dict[int, int]
 *   gasta 16 bytes por chave.
 * - `lugares`: a tabela de busca, com 2^bits lugares de 8 bytes. Lugar vazio
 *   é 0; ocupado guarda (marca << 32) | (posição da entrada + 1). A marca são
 *   os 32 bits de cima do hash da chave.
 *
 * Uma busca começa no lugar dado pelos bits de cima do hash e anda para o
 * lado até achar a chave ou um lugar vazio. Um lugar com marca diferente é
 * pulado sem ler a entrada (que fica em outra parte da memória), então a
 * busca quase sempre lê só uma linha de cache da tabela e uma da entrada.
 * Ao crescer, a posição nova sai da própria marca: nenhum hash é refeito.
 *
 * O código gerado lê `tamanho` direto (primeiro campo), para len(d). */
typedef struct {
    int64_t tamanho;     /* quantas chaves */
    int64_t chave_texto; /* 1: chaves str; 0: chaves int */
    int64_t tam_chave;   /* 8 (int) ou 24 (str, veja ChaveTexto); o valor começa aqui */
    int64_t tam_valor;   /* bytes de cada valor */
    int64_t tam_entrada; /* chave + valor, arredondado para múltiplo de 8 */
    int64_t cap;         /* quantas entradas cabem em `entradas` */
    char *entradas;
    uint64_t *lugares;
    int64_t bits;  /* a tabela tem 2^bits lugares (de 4 a 32) */
    int64_t forte; /* 1: usa SipHash (veja hash adaptativo, abaixo) */
    int64_t longe; /* uma busca passou de LIMITE_SONDAS lugares */
    /* A última busca: lugar e hash dela. `if k in d: d[k] += 1` procura a
     * mesma chave duas ou três vezes seguidas; as outras vezes começam aqui.
     * ult_ok: 0 nada guardado; 1 chave int ult_k (achada ou não). Chaves de
     * texto não usam: o caminho curto delas (lugar_texto) já é rápido. */
    int64_t ult_ok;
    int64_t ult_k;
    uint64_t ult_j, ult_h;
    /* 1: o código gerado adianta a leitura das buscas futuras (veja
     * src/adianta.rs). Só com chave int, hash rápido e tabela de 2^16
     * lugares ou mais (512 KB): numa menor, tudo já está no cache, e o
     * prefetch só custaria. Atualizado quando a tabela cresce ou fortalece. */
    int64_t adianta;
} NyxDict;

/* Chave de texto numa entrada: o texto e os primeiros 8 bytes dele (com
 * zeros depois do fim, se ele tem menos de 8). Comparar começa por `pre`, que
 * já está na entrada; para textos de até 8 bytes (a maioria das chaves), `n`
 * e `pre` iguais bastam, e os bytes do texto (em outro lugar da memória)
 * nem são lidos. Os 16 primeiros bytes são um NyxStr, que o código gerado lê
 * direto (nyx_dict_key_at). */
typedef struct {
    NyxStr s;
    uint64_t pre;
} ChaveTexto;

/* Com 32 bits de marca, a tabela vai até 2^32 lugares; cheia até a metade
 * (2^31 chaves, mais que D_MAX_CHAVES). */
#define D_MAX_CHAVES 2000000000

/* Chave secreta dos hashes, sorteada uma vez por execução, quando o primeiro
 * dicionário é criado (programas sem dicionário não pagam o sorteio).
 * Sem ela, quem escolhe as chaves de um dicionário (lidas de um arquivo ou
 * de um argumento) poderia escolher chaves que caem todas no mesmo lugar da
 * tabela, e cada busca passaria por todas elas (ataque HashDoS).
 * Não são static: o código gerado lê as duas para adiantar a leitura dos
 * dicionários grandes (veja src/adianta.rs), com o mesmo hash de lugar_int. */
uint64_t nyx_chave0, nyx_chave1;
#define chave0 nyx_chave0
#define chave1 nyx_chave1
static int chaves_prontas;

#define ROTL(x, b) (uint64_t)(((x) << (b)) | ((x) >> (64 - (b))))
#define SIPROUND                                                                                   \
    do {                                                                                           \
        v0 += v1;                                                                                  \
        v1 = ROTL(v1, 13);                                                                         \
        v1 ^= v0;                                                                                  \
        v0 = ROTL(v0, 32);                                                                         \
        v2 += v3;                                                                                  \
        v3 = ROTL(v3, 16);                                                                         \
        v3 ^= v2;                                                                                  \
        v0 += v3;                                                                                  \
        v3 = ROTL(v3, 21);                                                                         \
        v3 ^= v0;                                                                                  \
        v2 += v1;                                                                                  \
        v1 = ROTL(v1, 17);                                                                         \
        v1 ^= v2;                                                                                  \
        v2 = ROTL(v2, 32);                                                                         \
    } while (0)

/* SipHash-1-3, o mesmo hash dos dicionários do Python e do Rust: sem conhecer
 * a chave, não dá para achar chaves que colidem. */
static uint64_t siphash(const unsigned char *s, int64_t n) {
    uint64_t v0 = chave0 ^ 0x736F6D6570736575ull;
    uint64_t v1 = chave1 ^ 0x646F72616E646F6Dull;
    uint64_t v2 = chave0 ^ 0x6C7967656E657261ull;
    uint64_t v3 = chave1 ^ 0x7465646279746573ull;
    int64_t i = 0;
    for (; i + 8 <= n; i += 8) {
        uint64_t m;
        memcpy(&m, s + i, 8);
        v3 ^= m;
        SIPROUND;
        v0 ^= m;
    }
    uint64_t b = (uint64_t)n << 56;
    for (int64_t j = n - 1; j >= i; j--) b |= (uint64_t)s[j] << (8 * (j - i));
    v3 ^= b;
    SIPROUND;
    v0 ^= b;
    v2 ^= 0xFF;
    SIPROUND;
    SIPROUND;
    SIPROUND;
    return v0 ^ v1 ^ v2 ^ v3;
}

static uint64_t hash_int(int64_t k) { return siphash((const unsigned char *)&k, 8); }

static uint64_t hash_texto(const char *p, int64_t n) {
    return siphash((const unsigned char *)p, n);
}

/* Hash adaptativo: cada dicionário começa com um hash rápido, que também
 * usa a chave secreta (multiplicações de 128 bits). Sem a chave secreta, não
 * dá para escolher chaves que colidem nele. Mas ele não tem a garantia do
 * SipHash; então, se alguma busca passar por mais de LIMITE_SONDAS lugares
 * (o que, com um hash bom e a tabela no máximo meio cheia, praticamente não
 * acontece por acaso), o dicionário passa a usar o SipHash para sempre e
 * monta a tabela de novo. Assim o pior caso de uma busca continua limitado,
 * e o caso comum custa duas multiplicações em vez de quatro rodadas do
 * SipHash. */
#ifndef LIMITE_SONDAS /* o teste tests/runtime/dict_forte.c usa 1 */
#define LIMITE_SONDAS 1000
#endif

static uint64_t dobra(uint64_t a, uint64_t b) {
    __uint128_t m = (__uint128_t)a * b;
    return (uint64_t)m ^ (uint64_t)(m >> 64);
}

#define P0 0xa0761d6478bd642full
#define P1 0xe7037ed1a0b428dbull
#define P2 0x8ebc6af09c88c6e3ull
#define P3 0x589965cc75374cc3ull

/* Chave int: k * a + b, com a (ímpar) e b secretos, e a tabela usando só os
 * bits de cima do resultado: o hash "multiplica, soma e desloca", em que
 * cada bit de cima depende de todos os bits da chave. Sem conhecer chave0 e
 * chave1, a chance de duas chaves caírem no mesmo lugar é a de um sorteio;
 * e, se mesmo assim uma busca for longe demais, vale o SipHash (acima).
 * Chaves em progressão (k, k + p, k + 2p...) caem em lugares com a mesma
 * distância entre si, e o processador adianta a leitura deles. */
static uint64_t rapido_int(int64_t k) {
    return (uint64_t)k * (chave1 | 1) + chave0;
}

/* Os primeiros min(n, 8) bytes de p, com zeros no resto. Lê só bytes que
 * existem: de 4 a 7, os 4 primeiros e os 4 últimos (que se sobrepõem, com os
 * mesmos bytes nas mesmas posições); de 1 a 3, o primeiro, o do meio e o
 * último. */
static uint64_t prefixo(const char *p, int64_t n) {
    const unsigned char *s = (const unsigned char *)p;
    uint64_t m;
    if (n >= 8) {
        memcpy(&m, s, 8);
    } else if (n >= 4) {
        uint32_t a, b;
        memcpy(&a, s, 4);
        memcpy(&b, s + n - 4, 4);
        m = (uint64_t)a | ((uint64_t)b << (8 * (n - 4)));
    } else if (n > 0) {
        m = (uint64_t)s[0] | ((uint64_t)s[n >> 1] << (8 * (n >> 1))) |
            ((uint64_t)s[n - 1] << (8 * (n - 1)));
    } else {
        m = 0;
    }
    return m;
}

/* O texto de bytes p[0..n), na forma certa (veja o começo do arquivo): de 1 a
 * 8 bytes, a forma curta, sem memória; senão { p, n } (p continua sendo de
 * quem chamou). */
static NyxStr canonico(const char *p, int64_t n) {
    NyxStr s;
    if (n >= 1 && n <= 8) {
        s.p = (const char *)(uintptr_t)prefixo(p, n);
        s.n = n | TEXTO_CURTO;
    } else {
        s.p = p;
        s.n = n;
    }
    return s;
}

/* Os bytes de s: o próprio endereço na forma longa; na forma curta, buf
 * (8 bytes de quem chama), com os bytes copiados. Tamanho em *n. */
static const char *abre_texto(NyxStr s, char *buf, int64_t *n) {
    *n = TEXTO_TAMANHO(s.n);
    if (s.n >= 0) return s.p;
    uint64_t b = (uint64_t)(uintptr_t)s.p;
    memcpy(buf, &b, 8);
    return buf;
}

/* Hash rápido de um texto cujo prefixo (veja prefixo) é pre. Até 8 bytes,
 * n e pre já são o texto inteiro: uma multiplicação de 128 bits, dobrada. */
static uint64_t rapido_curto(uint64_t pre, int64_t n) {
    return dobra(pre ^ chave1 ^ P2, chave0 ^ ((uint64_t)n * P0) ^ P3);
}

static uint64_t rapido_texto(const char *p, int64_t n, uint64_t pre) {
    if (n <= 8) return rapido_curto(pre, n);
    const unsigned char *s = (const unsigned char *)p;
    uint64_t h = chave0 ^ ((uint64_t)n * P0);
    int64_t i = 0;
    for (; i + 8 <= n; i += 8) {
        uint64_t m;
        memcpy(&m, s + i, 8);
        h = dobra(m ^ chave1, h ^ P1);
    }
    /* o resto (0 a 7 bytes), lido sem chamar memcpy: de 4 a 7 bytes, os 4
     * primeiros e os 4 últimos (que se sobrepõem); de 1 a 3, o primeiro, o
     * do meio e o último. Com o tamanho já misturado em h, cada texto dá um
     * m diferente. */
    const unsigned char *t = s + i;
    int64_t r = n - i;
    uint64_t m = 0;
    if (r >= 4) {
        uint32_t a, b;
        memcpy(&a, t, 4);
        memcpy(&b, t + r - 4, 4);
        m = ((uint64_t)a << 32) | b;
    } else if (r > 0) {
        m = ((uint64_t)t[0] << 16) | ((uint64_t)t[r >> 1] << 8) | t[r - 1];
    }
    h = dobra(m ^ chave1 ^ P2, h ^ P3);
    return dobra(h ^ P0, h ^ chave0 ^ P1);
}

/* Mesmos n bytes? Textos curtos são comparados aqui mesmo, sem chamar
 * memcmp. */
static int iguais(const char *a, const char *b, int64_t n) {
    if (n > 16) return memcmp(a, b, (size_t)n) == 0;
    for (int64_t i = 0; i < n; i++)
        if (a[i] != b[i]) return 0;
    return 1;
}

/* Sorteia a chave com o gerador de números aleatórios do sistema. */
static void sorteia_chaves(void) {
    uint64_t k[2];
#ifdef _WIN32
    unsigned int *w = (unsigned int *)k;
    for (int i = 0; i < 4; i++) {
        if (rand_s(&w[i]) != 0) {
            fputs("erro: não consegui números aleatórios do sistema\n", stderr);
            exit(1);
        }
    }
#else
    if (getentropy(k, sizeof k) != 0) {
        fputs("erro: não consegui números aleatórios do sistema\n", stderr);
        exit(1);
    }
#endif
    chave0 = k[0];
    chave1 = k[1];
    chaves_prontas = 1;
}

static char *entrada(NyxDict *d, int64_t i) { return d->entradas + i * d->tam_entrada; }

static uint64_t *tabela_vazia(int64_t bits) {
    size_t n = bytes((int64_t)1 << bits, (int64_t)sizeof(uint64_t));
    uint64_t *t = calloc(n, 1); /* 0 = lugar vazio */
    if (!t) memoria_esgotada();
    return t;
}

NyxDict *nyx_dict_new(int64_t chave_texto, int64_t tam_valor) {
    if (!chaves_prontas) sorteia_chaves();
    NyxDict *d = aloca(sizeof(NyxDict));
    d->tamanho = 0;
    d->chave_texto = chave_texto;
    d->tam_chave = chave_texto ? (int64_t)sizeof(ChaveTexto) : 8;
    d->tam_valor = tam_valor;
    d->tam_entrada = d->tam_chave + ((tam_valor + 7) / 8) * 8;
    d->cap = 8;
    d->entradas = aloca(bytes(d->cap, d->tam_entrada));
    d->bits = 4;
    d->lugares = tabela_vazia(d->bits);
    d->forte = 0;
    d->longe = 0;
    d->ult_ok = 0;
    d->adianta = 0;
    return d;
}

/* Primeiro lugar de um hash: os `bits` bits de cima. */
static uint64_t inicio(NyxDict *d, uint64_t h) { return h >> (64 - d->bits); }

/* Lugar da chave na tabela: o dela, ou o vazio onde ela entraria. Uma versão
 * para cada tipo de chave, para a comparação não precisar decidir o tipo. */
static uint64_t procura_int(NyxDict *d, uint64_t h, int64_t k) {
    uint64_t mascara = ((uint64_t)1 << d->bits) - 1;
    uint32_t marca = (uint32_t)(h >> 32);
    int64_t sondas = 0;
    for (uint64_t j = inicio(d, h);; j = (j + 1) & mascara) {
        if (++sondas > LIMITE_SONDAS) d->longe = 1;
        uint64_t l = d->lugares[j];
        if (l == 0) return j;
        if ((uint32_t)(l >> 32) != marca) continue;
        int64_t c;
        memcpy(&c, entrada(d, (int64_t)(uint32_t)l - 1), 8);
        if (c == k) return j;
    }
}

/* A chave c é o texto (p, n), de prefixo pre? Os 8 primeiros bytes já foram
 * comparados por pre; só os depois deles são lidos. */
static int mesma_chave(const ChaveTexto *c, const char *p, int64_t n, uint64_t pre) {
    return TEXTO_TAMANHO(c->s.n) == n && c->pre == pre &&
           (n <= 8 || iguais(c->s.p + 8, p + 8, n - 8));
}

static uint64_t procura_texto(NyxDict *d, uint64_t h, const char *p, int64_t n, uint64_t pre) {
    uint64_t mascara = ((uint64_t)1 << d->bits) - 1;
    uint32_t marca = (uint32_t)(h >> 32);
    int64_t sondas = 0;
    for (uint64_t j = inicio(d, h);; j = (j + 1) & mascara) {
        if (++sondas > LIMITE_SONDAS) d->longe = 1;
        uint64_t l = d->lugares[j];
        if (l == 0) return j;
        if ((uint32_t)(l >> 32) != marca) continue;
        if (mesma_chave((const ChaveTexto *)entrada(d, (int64_t)(uint32_t)l - 1), p, n, pre))
            return j;
    }
}

/* Tabela mais de meio cheia: dobra. Cada lugar ocupado vai para a posição que
 * a marca dele indica na tabela nova (a marca são os bits de cima do hash). */
static void cresce_tabela(NyxDict *d) {
    d->ult_ok = 0;
    int64_t velho = (int64_t)1 << d->bits;
    uint64_t *antiga = d->lugares;
    d->bits++;
    d->lugares = tabela_vazia(d->bits);
    uint64_t mascara = ((uint64_t)1 << d->bits) - 1;
    for (int64_t i = 0; i < velho; i++) {
        uint64_t l = antiga[i];
        if (l == 0) continue;
        uint64_t j = (l >> 32) >> (32 - d->bits);
        while (d->lugares[j] != 0) j = (j + 1) & mascara;
        d->lugares[j] = l;
    }
    free(antiga);
    d->adianta = !d->chave_texto && !d->forte && d->bits >= 16;
}

/* Chave nova no lugar vazio j: abre uma entrada no fim, com o valor zerado,
 * e devolve o endereço do valor. */
static char *nova_entrada(NyxDict *d, uint64_t j, uint64_t h) {
    if (d->tamanho >= D_MAX_CHAVES) {
        fflush(stdout);
        fputs("erro: dicionário com chaves demais (o máximo é 2 bilhões)\n", stderr);
        exit(1);
    }
    if (d->tamanho == d->cap) {
        d->cap *= 2;
        d->entradas = realloc(d->entradas, bytes(d->cap, d->tam_entrada));
        if (!d->entradas) memoria_esgotada();
    }
    int64_t i = d->tamanho++;
    char *e = entrada(d, i);
    memset(e + d->tam_chave, 0, (size_t)(d->tam_entrada - d->tam_chave));
    d->lugares[j] = (h >> 32 << 32) | (uint64_t)(i + 1);
    return e;
}

/* Depois de pôr uma chave: se a tabela passou da metade, cresce. Mais
 * vazia, a busca acha a chave (ou o lugar vazio) em menos sondas; a tabela
 * gasta de 16 a 32 bytes por chave. */
static void confere_carga(NyxDict *d) {
    if (d->tamanho * 2 > ((int64_t)1 << d->bits)) cresce_tabela(d);
}

/* Uma busca foi longe demais com o hash rápido: passa para o SipHash e
 * põe cada chave de novo na tabela, com o hash novo. */
static void fortalece(NyxDict *d) {
    d->ult_ok = 0;
    d->forte = 1;
    d->longe = 0;
    d->adianta = 0;
    int64_t n = (int64_t)1 << d->bits;
    memset(d->lugares, 0, (size_t)n * sizeof(uint64_t));
    uint64_t mascara = (uint64_t)n - 1;
    for (int64_t i = 0; i < d->tamanho; i++) {
        char *e = entrada(d, i);
        uint64_t h;
        if (d->chave_texto) {
            NyxStr c;
            char buf[8];
            int64_t cn;
            memcpy(&c, e, sizeof c);
            const char *cp = abre_texto(c, buf, &cn);
            h = hash_texto(cp, cn);
        } else {
            int64_t k;
            memcpy(&k, e, 8);
            h = hash_int(k);
        }
        uint64_t j = inicio(d, h);
        while (d->lugares[j] != 0) j = (j + 1) & mascara;
        d->lugares[j] = (h >> 32 << 32) | (uint64_t)(i + 1);
    }
}

static void *lugar_int(NyxDict *d, int64_t k, int cria) {
    uint64_t h, j;
    if (d->ult_ok == 1 && d->ult_k == k) {
        /* mesma chave da última busca, e desde então só ela pode ter
         * entrado (toda busca guarda a sua chave aqui antes de inserir) e a
         * tabela não cresceu: o lugar continua o mesmo */
        h = d->ult_h;
        j = d->ult_j;
    } else {
        h = d->forte ? hash_int(k) : rapido_int(k);
        j = procura_int(d, h, k);
        if (d->longe && !d->forte) {
            fortalece(d);
            return lugar_int(d, k, cria);
        }
        d->ult_ok = 1;
        d->ult_k = k;
        d->ult_h = h;
        d->ult_j = j;
    }
    uint64_t l = d->lugares[j];
    if (l != 0) return entrada(d, (int64_t)(uint32_t)l - 1) + 8;
    if (!cria) return NULL;
    char *e = nova_entrada(d, j, h);
    memcpy(e, &k, 8);
    confere_carga(d);
    return e + 8;
}

/* Busca de chave de texto, o caso geral: chave longa, SipHash, chave nova
 * (que entra se `cria`), busca que foi longe demais. Fica numa função
 * separada para o caminho curto (lugar_texto) não pagar por ela. */
__attribute__((noinline)) static void *lugar_texto_geral(NyxDict *d, NyxStr k, const char *p,
                                                         int64_t n, uint64_t pre, int cria) {
    uint64_t h = d->forte ? hash_texto(p, n) : rapido_texto(p, n, pre);
    uint64_t j = procura_texto(d, h, p, n, pre);
    if (d->longe && !d->forte) {
        fortalece(d);
        return lugar_texto_geral(d, k, p, n, pre, cria);
    }
    uint64_t l = d->lugares[j];
    if (l != 0) return entrada(d, (int64_t)(uint32_t)l - 1) + sizeof(ChaveTexto);
    if (!cria) return NULL;
    char *e = nova_entrada(d, j, h);
    ChaveTexto c = {k, pre};
    memcpy(e, &c, sizeof c);
    confere_carga(d);
    return e + sizeof(ChaveTexto);
}

/* Busca de chave de texto. O caminho curto: chave de até 8 bytes que já está
 * no dicionário, com o hash rápido. Aí n e o prefixo são a chave inteira
 * (veja ChaveTexto): cada lugar com a mesma marca é conferido só na entrada,
 * sem ler o texto. Lugar vazio (chave nova) ou busca longa: caso geral, que
 * faz tudo de novo, com as mesmas regras (inclusive o limite de sondas do
 * hash adaptativo). */
static void *lugar_texto(NyxDict *d, const char *a, int64_t b, int cria) {
    /* a chave chega com os dois campos crus; de 1 a 8 bytes, o prefixo é o
     * próprio primeiro campo */
    NyxStr k = {a, b};
    char buf[8];
    int64_t n;
    const char *p = abre_texto(k, buf, &n);
    if (b >= 0 && n >= 1 && n <= 8) k = canonico(p, n); /* forma longa errada */
    uint64_t pre = b < 0 ? (uint64_t)(uintptr_t)a : prefixo(p, n);
    if (n <= 8 && !d->forte) {
        uint64_t h = rapido_curto(pre, n);
        uint64_t mascara = ((uint64_t)1 << d->bits) - 1;
        uint32_t marca = (uint32_t)(h >> 32);
        uint64_t j = inicio(d, h);
        /* no máximo 64 lugares, e nunca mais que o limite do hash
         * adaptativo: quem passa dele é o caso geral, que conta as sondas */
        int limite = LIMITE_SONDAS < 64 ? LIMITE_SONDAS : 64;
        for (int s = 0; s < limite; s++, j = (j + 1) & mascara) {
            uint64_t l = d->lugares[j];
            if (l == 0) {
                if (!cria) return NULL;
                break;
            }
            if ((uint32_t)(l >> 32) != marca) continue;
            ChaveTexto *c = (ChaveTexto *)entrada(d, (int64_t)(uint32_t)l - 1);
            if (c->s.n == k.n && c->pre == pre) return (char *)c + sizeof(ChaveTexto);
        }
    }
    return lugar_texto_geral(d, k, p, n, pre, cria);
}

/* d[k] = v: endereço onde guardar o valor (cria a chave se precisar). */
void *nyx_dict_put_int(NyxDict *d, int64_t k) { return lugar_int(d, k, 1); }
/* As de chave de texto recebem os dois campos crus do texto (a, b). */
void *nyx_dict_put_str(NyxDict *d, const char *a, int64_t b) { return lugar_texto(d, a, b, 1); }

/* k in d e d.get(k, padrão): endereço do valor, ou NULL. */
void *nyx_dict_find_int(NyxDict *d, int64_t k) { return lugar_int(d, k, 0); }
void *nyx_dict_find_str(NyxDict *d, const char *a, int64_t b) { return lugar_texto(d, a, b, 0); }

/* d[k]: endereço do valor; chave que não existe para o programa. */
void *nyx_dict_get_int(NyxDict *d, int64_t k, int64_t linha) {
    void *v = lugar_int(d, k, 0);
    if (!v) nyx_falha(linha, "a chave %lld não existe no dicionário", (long long)k);
    return v;
}

void *nyx_dict_get_str(NyxDict *d, const char *a, int64_t b, int64_t linha) {
    void *v = lugar_texto(d, a, b, 0);
    if (!v) {
        NyxStr k = {a, b};
        char buf[8];
        int64_t n;
        const char *p = abre_texto(k, buf, &n);
        nyx_falha(linha, "a chave \"%s\" não existe no dicionário", mostra(p, n));
    }
    return v;
}

/* Endereços da chave e do valor da entrada i (para imprimir e para o for). */
void *nyx_dict_key_at(NyxDict *d, int64_t i) { return entrada(d, i); }
void *nyx_dict_value_at(NyxDict *d, int64_t i) { return entrada(d, i) + d->tam_chave; }

/* d.keys() e d.values(): listas novas, na ordem de inserção. */
NyxList *nyx_dict_keys(NyxDict *d) {
    /* chave de texto: só o NyxStr, sem o prefixo */
    int64_t tam = d->chave_texto ? (int64_t)sizeof(NyxStr) : 8;
    NyxList *l = nyx_list_new(tam, d->tamanho);
    for (int64_t i = 0; i < d->tamanho; i++)
        memcpy(l->dados + i * tam, entrada(d, i), (size_t)tam);
    return l;
}

NyxList *nyx_dict_values(NyxDict *d) {
    NyxList *l = nyx_list_new(d->tam_valor, d->tamanho);
    for (int64_t i = 0; i < d->tamanho; i++)
        memcpy(l->dados + i * d->tam_valor, entrada(d, i) + d->tam_chave, (size_t)d->tam_valor);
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

/* Recursão funda demais enche a pilha. Sem isto, o sistema mata o programa
 * sem explicar (no Linux, com "Segmentation fault"). */
#define MSG_PILHA "erro: a pilha estourou (recursão funda demais?)\n"
#ifdef _WIN32
static LONG WINAPI pilha_estourou(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != EXCEPTION_STACK_OVERFLOW)
        return EXCEPTION_CONTINUE_SEARCH;
    fflush(stdout);
    fputs(MSG_PILHA, stderr);
    fflush(stderr);
    ExitProcess(1);
}

static void protege_pilha(void) {
    /* espaço guardado no fim da pilha para a função acima conseguir rodar */
    ULONG reserva = 64 * 1024;
    SetThreadStackGuarantee(&reserva);
    AddVectoredExceptionHandler(1, pilha_estourou);
}
#else
static void pilha_estourou(int sinal) {
    (void)sinal;
    fflush(stdout);
    static const char msg[] = MSG_PILHA;
    ssize_t r = write(2, msg, sizeof msg - 1);
    (void)r;
    _exit(1);
}

static void protege_pilha(void) {
#ifdef __linux__
    /* Pilha de até 64 MB, como no Windows (veja PILHA_MB em main.rs), em vez
     * dos 8 MB que o Linux costuma dar: a recursão pode ir 8 vezes mais
     * fundo. A pilha do programa principal cresce conforme é usada, até o
     * limite que vale na hora (e o Linux deixa pelo menos 128 MB livres
     * abaixo dela); a memória só é ocupada quando a recursão chega lá. */
    struct rlimit lim;
    const rlim_t quer = (rlim_t)64 << 20;
    if (getrlimit(RLIMIT_STACK, &lim) == 0 && lim.rlim_cur != RLIM_INFINITY && lim.rlim_cur < quer) {
        lim.rlim_cur = (lim.rlim_max == RLIM_INFINITY || lim.rlim_max >= quer) ? quer : lim.rlim_max;
        setrlimit(RLIMIT_STACK, &lim);
    }
#endif
    /* a função acima roda numa pilha separada, já que a normal acabou */
    stack_t pilha;
    pilha.ss_size = 64 * 1024;
    pilha.ss_sp = aloca(pilha.ss_size);
    pilha.ss_flags = 0;
    sigaltstack(&pilha, NULL);
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = pilha_estourou;
    sa.sa_flags = SA_ONSTACK;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGSEGV, &sa, NULL);
    sigaction(SIGBUS, &sa, NULL);
}
#endif

/* Chamada no começo do main gerado: prepara a proteção da pilha e guarda os
 * argumentos para args(). */
void nyx_init(int argc, char **argv) {
    protege_pilha();
    nyx_argc = argc;
    nyx_argv = argv;
}

#ifdef _WIN32
/* O argv do C no Windows não vem em UTF-8: pega a versão UTF-16 do sistema e
 * converte. A função que separa os argumentos fica no shell32.dll, que só é
 * carregado aqui, no primeiro args(): abrir uma DLL custa milissegundos, e
 * programas que não usam args() não pagam. */
typedef wchar_t **(WINAPI *SeparaArgs)(const wchar_t *, int *);

static void argumentos_utf8(void) {
    static int prontos;
    if (prontos) return;
    prontos = 1;
    HMODULE shell = LoadLibraryW(L"shell32.dll");
    SeparaArgs separa = shell ? (SeparaArgs)(void *)GetProcAddress(shell, "CommandLineToArgvW") : NULL;
    int n;
    wchar_t **largos = separa ? separa(GetCommandLineW(), &n) : NULL;
    if (largos) {
        nyx_argc = n;
        nyx_argv = aloca(bytes(n, (int64_t)sizeof(char *)));
        for (int i = 0; i < n; i++) nyx_argv[i] = para_utf8(largos[i]);
        LocalFree(largos);
    }
}
#endif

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
 * textos longos apontam direto para a memória do sistema (não copia). */
NyxList *nyx_args(void) {
#ifdef _WIN32
    argumentos_utf8();
#endif
    int64_t n = nyx_argc > 1 ? nyx_argc - 1 : 0;
    NyxList *l = nyx_list_new(sizeof(NyxStr), n);
    for (int64_t i = 0; i < n; i++) {
        NyxStr s = canonico(nyx_argv[i + 1], (int64_t)strlen(nyx_argv[i + 1]));
        memcpy(l->dados + i * (int64_t)sizeof(NyxStr), &s, sizeof s);
    }
    return l;
}

/* Texto da Nyx -> texto do C (com \0 no fim), para fopen e system. Um \0 no
 * meio cortaria o texto: "dados.txt\0.png" viraria "dados.txt", e quem
 * conferiu o final do nome seria enganado. Por isso ele é recusado. */
static char *texto_c(const char *p, int64_t n, const char *oque, int64_t linha) {
    if (n > 0 && memchr(p, 0, (size_t)n))
        nyx_falha(linha, "%s não pode ter o caractere \\0: \"%s\"", oque, mostra(p, n));
    char *c = aloca(bytes(n, 1) + 1);
    if (n) memcpy(c, p, (size_t)n);
    c[n] = 0;
    return c;
}

/* read_file(caminho): o arquivo inteiro, como texto. */
void nyx_read_file(const char *p, int64_t n, int64_t linha, NyxStr *out) {
    char *caminho = texto_c(p, n, "o caminho", linha);
    FILE *f = abre(caminho, "rb");
    if (!f) nyx_falha(linha, "não consegui abrir o arquivo '%s'", mostra(p, n));
    size_t cap = 4096, tam = 0;
    char *buf = aloca(cap);
    for (;;) {
        size_t lidos = fread(buf + tam, 1, cap - tam, f);
        tam += lidos;
        if (tam < cap) break;
        cap *= 2;
        buf = realloc(buf, cap);
        if (!buf) memoria_esgotada();
    }
    if (ferror(f)) nyx_falha(linha, "erro lendo o arquivo '%s'", mostra(p, n));
    fclose(f);
    free(caminho);
    *out = canonico(buf, (int64_t)tam);
}

/* write_file(caminho, texto): cria ou substitui o arquivo. */
void nyx_write_file(const char *p, int64_t n, const char *q, int64_t m, int64_t linha) {
    char *caminho = texto_c(p, n, "o caminho", linha);
    FILE *f = abre(caminho, "wb");
    if (!f) nyx_falha(linha, "não consegui criar o arquivo '%s'", mostra(p, n));
    if (fwrite(q, 1, (size_t)m, f) != (size_t)m || fclose(f) != 0)
        nyx_falha(linha, "erro gravando o arquivo '%s'", mostra(p, n));
    free(caminho);
}

/* exit(código) */
_Noreturn void nyx_exit(int64_t codigo) {
    fflush(stdout);
    exit((int)codigo);
}

/* run(comando): roda no terminal do sistema e devolve o código de saída.
 * O comando passa pelo terminal (sh ou cmd): quem monta o comando com um
 * texto vindo de fora precisa tomar cuidado com aspas, ; e & (veja o SPEC). */
int64_t nyx_run(const char *p, int64_t n, int64_t linha) {
    char *cmd = texto_c(p, n, "o comando", linha);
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

/* O texto com os n bytes de buf: na forma curta, ou copiado para memória
 * nova (buf pode ser da pilha de quem chama). */
static NyxStr copia(const char *buf, size_t n) {
    if (n <= 8) return canonico(buf, (int64_t)n);
    char *p = aloca_fixa(n);
    memcpy(p, buf, n);
    NyxStr s = {p, (int64_t)n};
    return s;
}

/* str(v): os dígitos de dois em dois, do fim para o começo, com uma
 * tabela dos pares de 00 a 99 (metade das divisões, e sem o snprintf, que
 * interpreta o formato a cada chamada). Até 8 caracteres, copia devolve a
 * forma curta, sem usar memória. */
static const char pares[201] = "00010203040506070809101112131415161718192021222324"
                               "25262728293031323334353637383940414243444546474849"
                               "50515253545556575859606162636465666768697071727374"
                               "75767778798081828384858687888990919293949596979899";

void nyx_str_from_i64(int64_t v, NyxStr *out) {
    char buf[24];
    char *fim = buf + sizeof buf, *p = fim;
    /* -2^63 também: o negativo em uint64_t é o próprio 2^63 */
    uint64_t u = v < 0 ? 0 - (uint64_t)v : (uint64_t)v;
    while (u >= 100) {
        uint64_t r = u % 100;
        u /= 100;
        p -= 2;
        memcpy(p, pares + 2 * r, 2);
    }
    if (u >= 10) {
        p -= 2;
        memcpy(p, pares + 2 * u, 2);
    } else {
        *--p = (char)('0' + u);
    }
    if (v < 0) *--p = '-';
    *out = copia(p, (size_t)(fim - p));
}

void nyx_str_from_f64(double v, NyxStr *out) {
    char buf[64];
    int n = formata_f64(v, buf, sizeof buf);
    *out = copia(buf, (size_t)n);
}

void nyx_str_from_bool(_Bool v, NyxStr *out) {
    *out = v ? canonico("true", 4) : canonico("false", 5);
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
        nyx_falha(linha, "int() não conseguiu converter \"%s\"", mostra(p, n));
    /* O menor int (-9223372036854775808) tem um a mais que o maior. */
    uint64_t limite = negativo ? (uint64_t)INT64_MAX + 1 : (uint64_t)INT64_MAX;
    uint64_t v = 0;
    while (i < n && eh_digito(p[i])) {
        uint64_t d = (uint64_t)(p[i] - '0');
        if (v > (limite - d) / 10)
            nyx_falha(linha, "número grande demais para int: \"%s\"", mostra(p, n));
        v = v * 10 + d;
        i++;
    }
    while (i < n && eh_espaco(p[i])) i++;
    if (i != n)
        nyx_falha(linha, "int() não conseguiu converter \"%s\"", mostra(p, n));
    return negativo ? (int64_t)(0 - v) : (int64_t)v;
}

double nyx_str_to_f64(const char *p, int64_t n, int64_t linha) {
    /* strtod precisa de \0 no fim, que os textos da Nyx não têm. */
    char *buf = aloca(bytes(n, 1) + 1);
    if (n > 0) memcpy(buf, p, (size_t)n);
    buf[n] = '\0';
    char *fim;
    double v = strtod(buf, &fim);
    int ok = fim != buf;
    while (*fim && eh_espaco(*fim)) fim++;
    /* tem que ter chegado ao fim de verdade: um \0 no meio do texto pararia o
     * strtod antes ("1.5\0x" seria lido como 1.5) */
    ok = ok && fim == buf + n;
    free(buf);
    if (!ok)
        nyx_falha(linha, "float() não conseguiu converter \"%s\"", mostra(p, n));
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
        nyx_falha(linha, "ord() precisa de exatamente um caractere; recebeu \"%s\"", mostra(p, n));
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
    if (cp < 0x80) {
        buf[0] = (char)cp;
        *out = canonico(buf, 1);
        return;
    }
    size_t n;
    if (cp < 0x800) {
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
