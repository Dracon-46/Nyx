/* Também confere as posições que o caminho curto de chave de texto
 * (@nyx_dict_texto_acha em src/codegen.rs) lê: forte no campo 9 e, na
 * ChaveTexto, o tamanho em 8, o prefixo em 16 e o valor em 24.
 *
 * Testa o campo `adianta` dos dicionários, que diz ao código gerado quando
 * vale adiantar a leitura das buscas futuras (veja src/adianta.rs): só com
 * chave int, hash rápido e tabela de 2^16 lugares ou mais. O código gerado
 * lê o campo pela posição (15) e repete o hash rápido (veja
 * @nyx_dict_adianta em src/codegen.rs): este teste confere as duas coisas.
 * Roda com tests/run_tests.sh. */
#include <stddef.h>
#include "../../runtime/nyx_rt.c"

const char *const nyx_arquivos[] = {"dict_adianta.c"};

static int falhas = 0;
static void confere(int ok, const char *o_que) {
    if (!ok) {
        printf("FALHOU: %s\n", o_que);
        falhas++;
    }
}

int main(void) {
    confere(offsetof(NyxDict, tam_entrada) == 4 * 8, "tam_entrada é o campo 4");
    confere(offsetof(NyxDict, entradas) == 6 * 8, "entradas é o campo 6");
    confere(offsetof(NyxDict, lugares) == 7 * 8, "lugares é o campo 7");
    confere(offsetof(NyxDict, bits) == 8 * 8, "bits é o campo 8");
    confere(offsetof(NyxDict, adianta) == 15 * 8, "adianta é o campo 15");
    confere(offsetof(NyxDict, forte) == 9 * 8, "forte é o campo 9");
    confere(offsetof(ChaveTexto, s.n) == 8, "tamanho da chave de texto em 8");
    confere(offsetof(ChaveTexto, pre) == 16, "prefixo da chave de texto em 16");
    confere(sizeof(ChaveTexto) == 24, "valor depois da chave de texto em 24");

    NyxDict *d = nyx_dict_new(0, 8);
    confere(d->adianta == 0, "dict int novo não pede prefetch");
    int ok = 1;
    for (int64_t k = 0; k < 40000; k++) {
        *(int64_t *)nyx_dict_put_int(d, k * 5) = k;
        if (d->adianta != (d->bits >= 16)) ok = 0;
    }
    confere(ok, "dict int pede prefetch só com 2^16 lugares ou mais");
    confere(d->adianta == 1, "dict int com 40000 chaves pede prefetch");
    /* o lugar que o código gerado calcula é onde a busca da chave
     * começa: andando dele para a frente, a chave aparece antes de
     * qualquer lugar vazio (com um hash diferente, quase nunca) */
    ok = 1;
    uint64_t mascara = ((uint64_t)1 << d->bits) - 1;
    for (int64_t k = 0; k < 40000; k++) {
        uint64_t h = (uint64_t)(k * 5) * (nyx_chave1 | 1) + nyx_chave0;
        int achou = 0;
        for (uint64_t j = h >> (64 - d->bits);; j = (j + 1) & mascara) {
            uint64_t l = d->lugares[j];
            if (l == 0) break;
            int64_t *e = (int64_t *)(d->entradas + ((uint32_t)l - 1) * d->tam_entrada);
            if (e[0] == k * 5) {
                achou = e[1] == k;
                break;
            }
        }
        if (!achou) ok = 0;
    }
    confere(ok, "hash do prefetch é o mesmo do runtime");

    NyxDict *t = nyx_dict_new(1, 8);
    static char nomes[40000][8];
    for (int i = 0; i < 40000; i++) {
        int n = snprintf(nomes[i], sizeof nomes[i], "k%d", i);
        *(int64_t *)nyx_dict_put_str(t, nomes[i], n) = i;
    }
    confere(t->adianta == 0, "dict de texto não pede prefetch");

    if (falhas == 0) printf("ok\n");
    return falhas != 0;
}
