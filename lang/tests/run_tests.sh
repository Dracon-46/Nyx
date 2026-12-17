#!/bin/bash
# Roda os testes:
#   tests/ok/*.nyx    devem rodar e imprimir exatamente o conteúdo do .out;
#   tests/err/*.nyx   devem falhar na compilação;
#   tests/falha/*.nyx devem compilar, parar com erro durante a execução, e a
#                     última linha de erro tem que ser igual ao .erro.
cd "$(dirname "$0")/.."
NYX=./target/release/nyx
pass=0; fail=0
for f in tests/ok/*.nyx; do
    # No Windows a saída usa \r\n no fim das linhas; o tr apaga o \r para comparar com o .out.
    got=$($NYX run "$f" 2>&1 | tr -d '\r')
    if [ "$got" == "$(cat "${f%.nyx}.out")" ]; then pass=$((pass+1)); else
        fail=$((fail+1)); echo "FALHOU: $f"; echo "$got"; fi
done
for f in tests/err/*.nyx; do
    if $NYX ir "$f" >/dev/null 2>/dev/null; then
        fail=$((fail+1)); echo "DEVIA FALHAR: $f"
    else pass=$((pass+1)); fi
done
for f in tests/falha/*.nyx; do
    if got=$($NYX run "$f" 2>&1 >/dev/null); then
        fail=$((fail+1)); echo "DEVIA PARAR COM ERRO: $f"
        continue
    fi
    got=$(printf '%s\n' "$got" | tr -d '\r' | tail -1)
    if [ "$got" == "$(cat "${f%.nyx}.erro")" ]; then pass=$((pass+1)); else
        fail=$((fail+1)); echo "MENSAGEM ERRADA: $f"; echo "$got"; fi
done
# testes do runtime em C, que mexem em coisas que um programa Nyx não alcança
for f in tests/runtime/*.c; do
    exe=$(mktemp -u).exe
    if clang -O2 -w -o "$exe" "$f" $( [ "$(uname -s)" = Linux ] && echo -lm ) && "$exe" > /dev/null; then
        pass=$((pass+1)); else fail=$((fail+1)); echo "FALHOU: $f"; "$exe"; fi
    rm -f "$exe"
done
echo "$pass passaram, $fail falharam"
[ $fail -eq 0 ]
