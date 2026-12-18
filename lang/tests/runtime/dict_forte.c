/* Testa a troca do hash rápido pelo SipHash nos dicionários (veja "hash
 * adaptativo" em runtime/nyx_rt.c). Com LIMITE_SONDAS 1, a troca acontece
 * logo nas primeiras colisões; depois dela, toda chave tem que continuar no
 * dicionário, com o mesmo valor. Roda com tests/run_tests.sh. */
#define LIMITE_SONDAS 1
#include "../../runtime/nyx_rt.c"

const char *const nyx_arquivos[] = {"dict_forte.c"};

static int falhas = 0;
static void confere(int ok, const char *o_que) {
    if (!ok) {
        printf("FALHOU: %s\n", o_que);
        falhas++;
    }
}

int main(void) {
    NyxDict *d = nyx_dict_new(0, 8);
    for (int64_t k = 0; k < 5000; k++) *(int64_t *)nyx_dict_put_int(d, k * 7) = k;
    confere(d->forte == 1, "dict int passou para o SipHash");
    confere(d->adianta == 0, "dict int com SipHash não pede prefetch");
    confere(d->tamanho == 5000, "dict int tem 5000 chaves");
    int ok = 1;
    for (int64_t k = 0; k < 5000; k++) {
        int64_t *v = nyx_dict_find_int(d, k * 7);
        if (!v || *v != k) ok = 0;
    }
    confere(ok, "dict int acha todas as chaves depois da troca");
    confere(nyx_dict_find_int(d, 3) == NULL, "dict int não acha chave que não entrou");

    NyxDict *t = nyx_dict_new(1, 8);
    char nomes[3000][8];
    for (int i = 0; i < 3000; i++) {
        int n = snprintf(nomes[i], sizeof nomes[i], "k%d", i);
        *(int64_t *)nyx_dict_put_str(t, nomes[i], n) = i;
    }
    confere(t->forte == 1, "dict texto passou para o SipHash");
    ok = 1;
    for (int i = 0; i < 3000; i++) {
        char outro[8];
        int n = snprintf(outro, sizeof outro, "k%d", i);
        int64_t *v = nyx_dict_find_str(t, outro, n);
        if (!v || *v != i) ok = 0;
    }
    confere(ok, "dict texto acha todas as chaves depois da troca");
    confere(nyx_dict_find_str(t, "zz", 2) == NULL, "dict texto não acha chave que não entrou");
    if (falhas == 0) printf("ok\n");
    return falhas != 0;
}
