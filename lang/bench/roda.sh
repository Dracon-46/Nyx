#!/bin/bash
# Compara a velocidade da Nyx com a do C, programa por programa.
#
# uso: bench/roda.sh [programas...]   (sem nada: todos os .nyx desta pasta)
#
# Para cada programa: compila o .c com clang -O2 e com -O2 -march=native, e o
# .nyx com nyx build; roda cada um 5 vezes e mostra o menor tempo, em
# milissegundos (inclui abrir o processo). Avisa se a saída da Nyx for
# diferente da do C. Precisa do compilador já feito: cargo build --release.
set -u
cd "$(dirname "$0")"
NYX=../target/release/nyx
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tempo() {
    local m=999999 s e v
    for _ in 1 2 3 4 5; do
        s=$(date +%s%N); "$1" > /dev/null; e=$(date +%s%N)
        v=$(( (e - s) / 1000000 )); [ $v -lt $m ] && m=$v
    done
    echo $m
}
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
