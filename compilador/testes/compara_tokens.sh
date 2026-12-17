#!/bin/bash
# Confere que o lexer escrito em Nyx (compilador/lexer.nyx) dá exatamente os
# mesmos tokens que o lexer em Rust (lang/src/lexer.rs), em todos os arquivos
# .nyx do repositório. Também compara as mensagens dos arquivos com erro.
#
# Precisa do compilador em Rust já construído: cd lang && cargo build --release
cd "$(dirname "$0")/../.."
NYX=./lang/target/release/nyx
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
$NYX build compilador/tokens.nyx -o "$TMP/tokens" || exit 1
pass=0; fail=0
while IFS= read -r f; do
    # As duas saídas, com as mensagens de erro junto (2>&1) e sem \r.
    esperado=$($NYX tokens "$f" 2>&1 | tr -d '\r')
    obtido=$("$TMP/tokens" "$f" 2>&1 | tr -d '\r')
    if [ "$esperado" == "$obtido" ]; then pass=$((pass+1)); else
        fail=$((fail+1)); echo "DIFERENTE: $f"
        diff <(echo "$esperado") <(echo "$obtido") | head -5
    fi
done < <(find lang compilador -name '*.nyx' -not -path '*/target/*' | sort)
echo "$pass iguais, $fail diferentes"
[ "$fail" == 0 ]
