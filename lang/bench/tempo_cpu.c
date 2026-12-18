/* Mede o tempo de CPU de um programa no Windows (usado por roda.sh).
 *
 * uso: tempo_cpu programa.exe [vezes]
 *
 * Roda o programa `vezes` vezes (padrão 5), com a saída jogada fora, e mostra
 * o menor tempo de CPU (usuário + sistema), em milissegundos. O tempo de
 * relógio, no Windows, inclui uns 200 ms de espera para abrir cada processo
 * (o antivírus examina o programa, por exemplo), que variam muito de uma vez
 * para outra e escondem a diferença entre os programas.
 *
 * O tempo de CPU que o Windows guarda (GetProcessTimes) anda de 15,6 em
 * 15,6 ms; por isso a conta usa os ciclos do processador que o programa
 * gastou (QueryProcessCycleTime), convertidos em milissegundos pela
 * velocidade do contador de ciclos, medida no começo.
 *
 * Processadores com núcleos de dois tipos (os da Intel desde a 12ª geração:
 * núcleos P, rápidos, e E, econômicos) dão tempos muito diferentes conforme
 * o núcleo em que o Windows põe o programa. Por isso o programa medido fica
 * preso a um núcleo do tipo mais rápido. */
#include <intrin.h>
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

/* Ciclos do contador (o mesmo de QueryProcessCycleTime) por milissegundo:
 * conta os ciclos durante 200 ms do relógio de alta precisão. */
/* Máscara com um processador lógico do tipo mais rápido (a maior "classe
 * de eficiência"), o último deles; 0 se não deu para saber. */
static DWORD_PTR nucleo_rapido(void) {
    ULONG tam = 0;
    GetSystemCpuSetInformation(NULL, 0, &tam, GetCurrentProcess(), 0);
    if (tam == 0) return 0;
    char *buf = malloc(tam);
    if (!buf || !GetSystemCpuSetInformation((PSYSTEM_CPU_SET_INFORMATION)buf, tam, &tam,
                                            GetCurrentProcess(), 0)) {
        free(buf);
        return 0;
    }
    int melhor = -1, qual = -1;
    for (ULONG i = 0; i < tam;) {
        PSYSTEM_CPU_SET_INFORMATION c = (PSYSTEM_CPU_SET_INFORMATION)(buf + i);
        if (c->Type == CpuSetInformation && c->CpuSet.Group == 0 &&
            c->CpuSet.LogicalProcessorIndex < 8 * sizeof(DWORD_PTR) &&
            c->CpuSet.EfficiencyClass >= melhor) {
            melhor = c->CpuSet.EfficiencyClass;
            qual = c->CpuSet.LogicalProcessorIndex;
        }
        i += c->Size;
    }
    free(buf);
    return qual < 0 ? 0 : (DWORD_PTR)1 << qual;
}

static double ciclos_por_ms(void) {
    LARGE_INTEGER f, a, b;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&a);
    unsigned long long c0 = __rdtsc();
    do QueryPerformanceCounter(&b);
    while (b.QuadPart - a.QuadPart < f.QuadPart / 5);
    unsigned long long c1 = __rdtsc();
    return (double)(c1 - c0) / ((double)(b.QuadPart - a.QuadPart) * 1000.0 / (double)f.QuadPart);
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fputs("uso: tempo_cpu programa.exe [vezes]\n", stderr);
        return 2;
    }
    int vezes = argc > 2 ? atoi(argv[2]) : 5;
    DWORD_PTR mascara = nucleo_rapido();
    if (mascara) SetProcessAffinityMask(GetCurrentProcess(), mascara);
    double melhor = -1, cms = ciclos_por_ms();
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE nul = CreateFileA("NUL", GENERIC_WRITE, FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0, NULL);
    for (int i = 0; i < vezes; i++) {
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdOutput = nul;
        si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        si.hStdInput = NULL;
        if (!CreateProcessA(argv[1], NULL, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            fprintf(stderr, "tempo_cpu: não consegui rodar %s\n", argv[1]);
            return 1;
        }
        WaitForSingleObject(pi.hProcess, INFINITE);
        ULONG64 ciclos = 0;
        QueryProcessCycleTime(pi.hProcess, &ciclos);
        double t = (double)ciclos / cms;
        if (melhor < 0 || t < melhor) melhor = t;
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    printf("%.0f\n", melhor);
    return 0;
}
