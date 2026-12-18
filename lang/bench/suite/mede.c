/* Mede um programa para a suíte (roda.sh): tempo de CPU e pico de memória.
 *
 * uso: mede programa [vezes]
 *
 * Roda o programa `vezes` vezes (padrão 3), com a saída jogada fora, e
 * mostra duas colunas: o menor tempo de CPU (usuário + sistema), em
 * milissegundos, e o maior pico de memória RAM ocupada, em KB.
 *
 * No Windows, o tempo vem dos ciclos que o processo gastou (como em
 * ../tempo_cpu.c, que explica o porquê), o programa fica preso a um núcleo
 * do tipo mais rápido, e a memória é o pico do "working set"
 * (PeakWorkingSetSize). Nos outros sistemas, os dois vêm de wait4 (ru_utime
 * + ru_stime e ru_maxrss). */
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <intrin.h>
#include <windows.h>
#include <psapi.h>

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
        fputs("uso: mede programa [vezes]\n", stderr);
        return 2;
    }
    int vezes = argc > 2 ? atoi(argv[2]) : 3;
    DWORD_PTR mascara = nucleo_rapido();
    if (mascara) SetProcessAffinityMask(GetCurrentProcess(), mascara);
    double melhor = -1, cms = ciclos_por_ms();
    SIZE_T pico = 0;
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
            fprintf(stderr, "mede: não consegui rodar %s\n", argv[1]);
            return 1;
        }
        WaitForSingleObject(pi.hProcess, INFINITE);
        ULONG64 ciclos = 0;
        QueryProcessCycleTime(pi.hProcess, &ciclos);
        PROCESS_MEMORY_COUNTERS m = {sizeof m};
        if (GetProcessMemoryInfo(pi.hProcess, &m, sizeof m) && m.PeakWorkingSetSize > pico)
            pico = m.PeakWorkingSetSize;
        double t = (double)ciclos / cms;
        if (melhor < 0 || t < melhor) melhor = t;
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
    printf("%.0f %llu\n", melhor, (unsigned long long)(pico / 1024));
    return 0;
}
#else
#include <fcntl.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fputs("uso: mede programa [vezes]\n", stderr);
        return 2;
    }
    int vezes = argc > 2 ? atoi(argv[2]) : 3;
    double melhor = -1;
    long pico = 0;
    for (int i = 0; i < vezes; i++) {
        pid_t p = fork();
        if (p == 0) {
            int nul = open("/dev/null", O_WRONLY);
            dup2(nul, 1);
            char *a[] = {argv[1], NULL};
            execv(argv[1], a);
            _exit(127);
        }
        int st;
        struct rusage r;
        wait4(p, &st, 0, &r);
        double t = (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000.0 +
                   (r.ru_utime.tv_usec + r.ru_stime.tv_usec) / 1000.0;
        if (melhor < 0 || t < melhor) melhor = t;
#ifdef __APPLE__
        long kb = r.ru_maxrss / 1024; /* no macOS vem em bytes */
#else
        long kb = r.ru_maxrss;
#endif
        if (kb > pico) pico = kb;
    }
    printf("%.0f %ld\n", melhor, pico);
    return 0;
}
#endif
