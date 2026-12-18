#!/bin/bash
# Compara a velocidade da Nyx com a do C, programa por programa.
#
# uso: bench/roda.sh [programas...]   (sem nada: todos os .nyx desta pasta)
#
# Para cada programa: compila o .c com clang -O2 e com -O2 -march=native, e o
# .nyx com nyx build; roda cada um 5 vezes e mostra o menor tempo de CPU
# (usuário + sistema), em milissegundos. Avisa se a saída da Nyx for
# diferente da do C. Precisa do compilador já feito: cargo build --release.
#
# Tempo de CPU, e não de relógio: no Windows, abrir um processo leva uns
# 200 ms de espera (o antivírus examina o programa), que variam muito e
# escondem a diferença entre os programas. Lá, o tempo vem de tempo_cpu.c;
# nos outros sistemas, do `time` do bash.
set -u
cd "$(dirname "$0")"
NYX=../target/release/nyx
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
    clang -O2 tempo_cpu.c -o "$tmp/tempo_cpu.exe" || exit 1
    tempo() { "$tmp/tempo_cpu.exe" "$(cygpath -w "$1")" 5; }
    ;;
*)
    tempo() {
        local m=999999 v TIMEFORMAT='%3U %3S'
        for _ in 1 2 3 4 5; do
            v=$({ time "$1" > /dev/null; } 2>&1 | awk '{ printf "%d", ($1 + $2) * 1000 }')
            [ "$v" -lt $m ] && m=$v
        done
        echo $m
    }
    ;;
esac
progs="$*"
[ -z "$progs" ] && progs=$(ls *.nyx | sed 's/\.nyx$//')
printf "%-10s %8s %10s %8s\n" programa "C -O2" "C native" Nyx
for p in $progs; do
    clang -O2 "$p.c" -o "$tmp/c_$p.exe" 2>/dev/null || { echo "$p: clang falhou"; continue; }
    clang -O2 -march=native "$p.c" -o "$tmp/cn_$p.exe" 2>/dev/null
    $NYX build "$p.nyx" -o "$tmp/n_$p.exe" || { echo "$p: nyx falhou"; continue; }
    a=$("$tmp/c_$p.exe" | tr -d '\r' | md5sum)
    b=$("$tmp/n_$p.exe" | tr -d '\r' | md5sum)
    aviso=""; [ "$a" != "$b" ] && aviso="  SAÍDA DIFERENTE"
    printf "%-10s %8s %10s %8s%s\n" "$p" "$(tempo "$tmp/c_$p.exe")" \
        "$(tempo "$tmp/cn_$p.exe")" "$(tempo "$tmp/n_$p.exe")" "$aviso"
done
