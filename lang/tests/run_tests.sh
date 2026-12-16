#!/bin/bash
# Roda os testes: tests/ok/*.nyx devem rodar com a saída de .out,
# tests/err/*.nyx devem falhar na compilação.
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
    if $NYX ir "$f" >/dev/null 2>/tmp/nyx_err; then
        fail=$((fail+1)); echo "DEVIA FALHAR: $f"
    else pass=$((pass+1)); fi
done
echo "$pass passaram, $fail falharam"
[ $fail -eq 0 ]
