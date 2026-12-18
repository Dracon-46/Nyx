#!/bin/bash
# Os mesmos programas de roda.sh, com números bem maiores: cada um leva
# segundos, e não milissegundos. Assim a espera para abrir o processo e as
# variações da máquina ficam pequenas perto do tempo total.
#
# uso: bench/pesado.sh [programas...]   (sem nada: todos)
#
# Cada programa roda uma vez só. Mostra o tempo de relógio e, no Windows,
# também o tempo de CPU (tempo_cpu.c), em segundos.
#
# arvores, palavras e textos ficam menores que os outros: a Nyx ainda não
# devolve memória (falta o gerenciamento de memória), e com 20 segundos eles
# passariam de vários GB.
set -u
cd "$(dirname "$0")"
NYX=../target/release/nyx
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# programa e a troca (sed) que aumenta os números, igual no .nyx e no .c
declare -A troca=(
    [arvores]='s/maxd = 14/maxd = 16/; s/maxd=14/maxd=16/'
    [collatz]='s/3000000/100000000/g'
    [crivo]='s/50000000/500000000/g'
    [dict_int]='s/2000000/400000000/g'
    [espectral]='s/n = 2000/n = 22000/; s/n=2000/n=22000/'
    [fannkuch]='s/(10))/(12))/'
    [fib]='s/fib(40)/fib(49)/'
    [laco]='s/200000000/40000000000/g'
    [mandel]='s/n = 1600/n = 16000/; s/n=1600/n=16000/'
    [matriz]='s/n = 400/n = 4000/; s/n=400/n=4000/'
    [palavras]='s/2000000/80000000/g'
    [quicksort]='s/3000000/100000000/g'
    [textos]='s/300000/20000000/g'
)

windows=0
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) windows=1 ;; esac
[ $windows = 1 ] && { clang -O2 tempo_cpu.c -o "$tmp/tempo_cpu.exe" || exit 1; }

# roda uma vez; escreve "relógio cpu" em segundos (cpu: "-" fora do Windows)
mede() {
    local s e cpu="-"
    s=$(date +%s%N)
    if [ $windows = 1 ]; then
        cpu=$("$tmp/tempo_cpu.exe" "$(cygpath -w "$1")" 1)
        cpu=$(awk -v m="$cpu" 'BEGIN { printf "%.2f", m / 1000 }')
    else
        "$1" > /dev/null
    fi
    e=$(date +%s%N)
    printf "%6.2f %6s" "$(awk -v n=$((e - s)) 'BEGIN { print n / 1e9 }')" "$cpu"
}

progs="$*"
[ -z "$progs" ] && progs=$(printf "%s\n" "${!troca[@]}" | sort)
printf "%-10s %15s %15s %15s   %s\n" "" "C -O2" "C native" "Nyx" ""
printf "%-10s %15s %15s %15s   %s\n" programa "relógio cpu" "relógio cpu" "relógio cpu" "Nyx / C native"
for p in $progs; do
    sed "${troca[$p]}" "$p.c" > "$tmp/$p.c"
    sed "${troca[$p]}" "$p.nyx" > "$tmp/$p.nyx"
    clang -O2 "$tmp/$p.c" -o "$tmp/c_$p.exe" 2>/dev/null || { echo "$p: clang falhou"; continue; }
    clang -O2 -march=native "$tmp/$p.c" -o "$tmp/cn_$p.exe" 2>/dev/null
    $NYX build "$tmp/$p.nyx" -o "$tmp/n_$p.exe" || { echo "$p: nyx falhou"; continue; }
    a=$(mede "$tmp/c_$p.exe")
    b=$(mede "$tmp/cn_$p.exe")
    c=$(mede "$tmp/n_$p.exe")
    # razão pelo tempo de CPU (no Windows) ou pelo de relógio
    razao=$(echo "$c $b" | awk '{ x = $2 == "-" ? $1 : $2; y = $4 == "-" ? $3 : $4
        if (y > 0) printf "%.2f", x / y }')
    printf "%-10s %15s %15s %15s   %s\n" "$p" "$a" "$b" "$c" "$razao"
done
