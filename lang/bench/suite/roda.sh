#!/bin/bash
# Suíte de testes da Nyx: recursos, desempenho contra C e Rust, compilador e
# estresse. Veja LEIAME.md.
#
# uso: bench/suite/roda.sh [basico] [desempenho] [compilador] [estresse]
#      (sem nada: as quatro partes)
#      VEZES=5 bench/suite/roda.sh desempenho   (padrão: 3 execuções por programa)
#      SO="fib mandel" bench/suite/roda.sh desempenho   (só esses programas)
#
# Precisa do compilador já feito (cd lang && cargo build --release), do clang
# e do rustc no PATH. Tempos em milissegundos de CPU (o menor de VEZES
# execuções), memória em MB (o maior pico de RAM), executáveis em KB e
# compilação em milissegundos de relógio.
set -u
cd "$(dirname "$0")"
SUITE=$(pwd)
NYX=$SUITE/../../target/release/nyx
VEZES=${VEZES:-3}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
[ -x "$NYX" ] || [ -x "$NYX.exe" ] || { echo "falta o compilador: cd lang && cargo build --release"; exit 1; }

case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) EXE=.exe; caminho() { cygpath -w "$1"; } ;;
*) EXE=; caminho() { echo "$1"; } ;;
esac
clang -O2 mede.c -o "$tmp/mede$EXE" || exit 1
mede() { "$tmp/mede$EXE" "$(caminho "$1")" "$VEZES"; }
agora() { date +%s%N; }
ms_desde() { echo $(( ($(agora) - $1) / 1000000 )); }
tamanho_kb() { echo $(( $(wc -c < "$1") / 1024 )); }

# Compiladores das três linguagens, todos com o melhor para esta máquina.
compila_c() { clang -O2 -march=native -w "$1" -o "$2" $( [ -z "$EXE" ] && echo -lm ); }
compila_rs() { rustc -C opt-level=3 -C target-cpu=native -C codegen-units=1 "$1" -o "$2" 2>/dev/null; }
compila_nyx() { "$NYX" build "$1" -o "$2"; }

partes="$*"
[ -z "$partes" ] && partes="basico desempenho compilador estresse"
falhas=0

# ---------------------------------------------------------------- básico
basico() {
    echo "## Básico: recursos da linguagem"
    echo
    local ok=0 ruim=0 f got
    for f in basico/*.nyx; do
        got=$("$NYX" run "$f" 2>&1 | tr -d '\r')
        if [ "$got" == "$(cat "${f%.nyx}.esperado")" ]; then ok=$((ok + 1)); else
            ruim=$((ruim + 1)); echo "- FALHOU: $f"; fi
    done
    # programas errados: a compilação tem que parar com a mensagem esperada
    # (a primeira linha, sem o caminho do arquivo)
    for f in basico/erros/*.nyx; do
        if got=$("$NYX" ir "$f" 2>&1 >/dev/null); then
            ruim=$((ruim + 1)); echo "- DEVIA DAR ERRO: $f"; continue
        fi
        got=$(printf '%s\n' "$got" | head -1 | tr -d '\r' | sed 's/^.*\.nyx://')
        if [ "$got" == "$(cat "${f%.nyx}.esperado")" ]; then ok=$((ok + 1)); else
            ruim=$((ruim + 1)); echo "- MENSAGEM ERRADA: $f: $got"; fi
    done
    echo "$ok passaram, $ruim falharam"
    echo
    falhas=$((falhas + ruim))
}

# ------------------------------------------------------------ desempenho
# Programas que existem em Nyx, C e Rust, com a mesma saída: os de bench/ e
# os de suite/desempenho/.
fonte() { if [ -f "../$1.nyx" ]; then echo "../$1"; else echo "desempenho/$1"; fi; }
programas() {
    if [ -n "${SO:-}" ]; then echo $SO; return; fi
    { for f in ../*.nyx; do [ -f "${f%.nyx}.rs" ] && basename "${f%.nyx}"; done
      for f in desempenho/*.nyx; do basename "${f%.nyx}"; done; } | sort
}
pct() { # quanto a Nyx (b) é mais rápida que o melhor dos outros (a), em %
    awk -v a="$1" -v b="$2" 'BEGIN { if (b <= 0) b = 1; printf "%+.0f%%", (a / b - 1) * 100 }'
}
mb() { awk -v k="$1" 'BEGIN { printf "%.1f", k / 1024 }'; }

desempenho() {
    echo "## Desempenho: Nyx contra C (clang -O2 -march=native) e Rust (rustc -C opt-level=3 -C target-cpu=native)"
    echo
    local tabela2="" p f t0 cc cr cn sc sr sn tc tr tn mc mr mn melhor marca
    echo "| programa | C ms | Rust ms | Nyx ms | Nyx vs melhor | RAM C | RAM Rust | RAM Nyx |"
    echo "|---|---:|---:|---:|---:|---:|---:|---:|"
    for p in $(programas); do
        f=$(fonte "$p")
        t0=$(agora); compila_c "$f.c" "$tmp/c_$p$EXE" || { echo "| $p | clang falhou |"; continue; }; cc=$(ms_desde "$t0")
        t0=$(agora); compila_rs "$f.rs" "$tmp/r_$p$EXE" || { echo "| $p | rustc falhou |"; continue; }; cr=$(ms_desde "$t0")
        t0=$(agora); compila_nyx "$f.nyx" "$tmp/n_$p$EXE" || { echo "| $p | nyx falhou |"; falhas=$((falhas + 1)); continue; }; cn=$(ms_desde "$t0")
        sc=$("$tmp/c_$p$EXE" | tr -d '\r' | md5sum)
        sr=$("$tmp/r_$p$EXE" | tr -d '\r' | md5sum)
        sn=$("$tmp/n_$p$EXE" | tr -d '\r' | md5sum)
        marca=""
        if [ "$sn" != "$sc" ] || [ "$sr" != "$sc" ]; then marca=" (SAÍDA DIFERENTE)"; falhas=$((falhas + 1)); fi
        read -r tc mc <<< "$(mede "$tmp/c_$p$EXE")"
        read -r tr mr <<< "$(mede "$tmp/r_$p$EXE")"
        read -r tn mn <<< "$(mede "$tmp/n_$p$EXE")"
        melhor=$tc; [ "$tr" -lt "$melhor" ] && melhor=$tr
        echo "| $p$marca | $tc | $tr | $tn | $(pct "$melhor" "$tn") | $(mb "$mc") | $(mb "$mr") | $(mb "$mn") |"
        tabela2+="| $p | $(tamanho_kb "$tmp/c_$p$EXE") | $(tamanho_kb "$tmp/r_$p$EXE") | $(tamanho_kb "$tmp/n_$p$EXE") | $cc | $cr | $cn |"$'\n'
    done
    echo
    echo "Executável (KB) e tempo de compilação (ms):"
    echo
    echo "| programa | exe C | exe Rust | exe Nyx | compila C | compila Rust | compila Nyx |"
    echo "|---|---:|---:|---:|---:|---:|---:|"
    printf '%s' "$tabela2"
    echo
}

# ------------------------------------------------------------ compilador
# Programa grande gerado (N funções) nas três linguagens: tempo de compilação,
# tamanho do executável e a mesma saída.
gera_grande() { # $1 = número de funções, $2 = pasta
    local n=$1 d=$2 i
    {   for ((i = 0; i < n; i++)); do
            printf 'func f%d(x: int) -> int:\n    a = x + %d\n    b = a * 3\n    if b %% 2 == 0:\n        b = b / 2\n    else:\n        b = b + 1\n    return b %% 1000003\n\n' $i $i
        done
        echo "t = 1"
        for ((i = 0; i < n; i++)); do echo "t = (t + f$i(t)) % 1000003"; done
        echo "print(t)"
    } > "$d/grande.nyx"
    {   echo "#include <stdio.h>"
        for ((i = 0; i < n; i++)); do
            printf 'static long long f%d(long long x) {\n    long long a = x + %d;\n    long long b = a * 3;\n    if (b %% 2 == 0) {\n        b = b / 2;\n    } else {\n        b = b + 1;\n    }\n    return b %% 1000003;\n}\n' $i $i
        done
        echo "int main(void) {"
        echo "    long long t = 1;"
        for ((i = 0; i < n; i++)); do echo "    t = (t + f$i(t)) % 1000003;"; done
        echo '    printf("%lld\n", t);'
        echo "    return 0;"
        echo "}"
    } > "$d/grande.c"
    {   for ((i = 0; i < n; i++)); do
            printf 'fn f%d(x: i64) -> i64 {\n    let a = x + %d;\n    let mut b = a * 3;\n    if b %% 2 == 0 {\n        b = b / 2;\n    } else {\n        b = b + 1;\n    }\n    b %% 1000003\n}\n' $i $i
        done
        echo "fn main() {"
        echo "    let mut t: i64 = std::hint::black_box(1);"
        for ((i = 0; i < n; i++)); do echo "    t = (t + f$i(t)) % 1000003;"; done
        echo '    println!("{}", t);'
        echo "}"
    } > "$d/grande.rs"
}

compilador() {
    echo "## Compilador: tempo de compilação e tamanho do executável"
    echo
    echo "| programa | linhas Nyx | compila C | compila Rust | compila Nyx | exe C | exe Rust | exe Nyx | saída |"
    echo "|---|---:|---:|---:|---:|---:|---:|---:|---|"
    local n d t0 cc cr cn s
    mkdir -p "$tmp/pequeno"
    printf 'print("oi")\n' > "$tmp/pequeno/p.nyx"
    printf '#include <stdio.h>\nint main(void) { puts("oi"); return 0; }\n' > "$tmp/pequeno/p.c"
    printf 'fn main() { println!("oi"); }\n' > "$tmp/pequeno/p.rs"
    t0=$(agora); compila_c "$tmp/pequeno/p.c" "$tmp/pequeno/c$EXE"; cc=$(ms_desde "$t0")
    t0=$(agora); compila_rs "$tmp/pequeno/p.rs" "$tmp/pequeno/r$EXE"; cr=$(ms_desde "$t0")
    t0=$(agora); compila_nyx "$tmp/pequeno/p.nyx" "$tmp/pequeno/n$EXE"; cn=$(ms_desde "$t0")
    echo "| oi (1 linha) | 1 | $cc | $cr | $cn | $(tamanho_kb "$tmp/pequeno/c$EXE") | $(tamanho_kb "$tmp/pequeno/r$EXE") | $(tamanho_kb "$tmp/pequeno/n$EXE") | ok |"
    for n in 500 2000 5000; do
        d="$tmp/g$n"; mkdir -p "$d"; gera_grande $n "$d"
        t0=$(agora); compila_c "$d/grande.c" "$d/c$EXE"; cc=$(ms_desde "$t0")
        t0=$(agora); compila_rs "$d/grande.rs" "$d/r$EXE"; cr=$(ms_desde "$t0")
        t0=$(agora); compila_nyx "$d/grande.nyx" "$d/n$EXE"; cn=$(ms_desde "$t0")
        s="ok"
        if [ "$("$d/c$EXE" | tr -d '\r')" != "$("$d/n$EXE" | tr -d '\r')" ] ||
           [ "$("$d/r$EXE" | tr -d '\r')" != "$("$d/n$EXE" | tr -d '\r')" ]; then s="DIFERENTE"; falhas=$((falhas + 1)); fi
        echo "| $n funções | $(wc -l < "$d/grande.nyx") | $cc | $cr | $cn | $(tamanho_kb "$d/c$EXE") | $(tamanho_kb "$d/r$EXE") | $(tamanho_kb "$d/n$EXE") | $s |"
    done
    echo
}

# -------------------------------------------------------------- estresse
estresse() {
    echo "## Estresse: limites e falhas"
    echo
    local ok=0 ruim=0 f b got err ec
    echo "| teste | resultado | tempo ms | RAM MB |"
    echo "|---|---|---:|---:|"
    for f in estresse/*.nyx; do
        b=${f%.nyx}
        "$NYX" build "$f" -o "$tmp/e$EXE" 2>"$tmp/err" || { echo "| $(basename "$b") | NÃO COMPILOU |"; ruim=$((ruim + 1)); continue; }
        "$tmp/e$EXE" > "$tmp/saida" 2> "$tmp/err"; ec=$?
        got=$(tr -d '\r' < "$tmp/saida")
        err=$(tail -1 "$tmp/err" | tr -d '\r')
        local certo=1
        [ "$got" == "$(cat "$b.esperado")" ] || certo=0
        if [ -f "$b.erro" ]; then
            { [ $ec -eq 1 ] && [ "$err" == "$(cat "$b.erro")" ]; } || certo=0
        else
            [ $ec -eq 0 ] || certo=0
        fi
        read -r t m <<< "$("$tmp/mede$EXE" "$(caminho "$tmp/e$EXE")" 1 2>/dev/null)"
        if [ $certo -eq 1 ]; then
            ok=$((ok + 1))
            if [ -f "$b.erro" ]; then got="para com: ${err#erro na linha *: }"; else got="ok"; fi
        else
            ruim=$((ruim + 1)); got="FALHOU (saída: $got / erro: $err)"
        fi
        echo "| $(basename "$b") | $got | $t | $(mb "$m") |"
    done
    echo
    # Expressões enormes, geradas: parênteses dentro de parênteses e somas
    # muito longas. O compilador tem que compilar ou recusar com mensagem,
    # nunca quebrar.
    local d e esperado
    for d in 100 1000 10000 100000; do
        e=$(printf '(%.0s' $(seq $d)); e+="1"; e+=$(printf ')%.0s' $(seq $d))
        printf 'print(%s)\n' "$e" > "$tmp/x.nyx"
        esperado=1
        conta_expr "$d parênteses" "$esperado"
    done
    for d in 1000 10000 100000; do
        { printf 'x = 1\nprint(x'; for ((i = 0; i < d; i++)); do printf ' + x'; done; printf ')\n'; } > "$tmp/x.nyx"
        conta_expr "soma de $d termos" $((d + 1))
    done
    echo
    # Programas quebrados: cada programa da suíte cortado em vários pontos e
    # com um byte apagado. O compilador tem que aceitar (se ainda for
    # válido) ou recusar com "erro", nunca travar nem dar pânico.
    local total=0 limpos=0 quebrou=0 tam p
    for f in basico/*.nyx desempenho/*.nyx ../*.nyx; do
        tam=$(wc -c < "$f")
        for p in 1 2 3 4 5 6 7 8 9; do
            p=$((tam * p / 10))
            head -c $p "$f" > "$tmp/q1.nyx"
            { head -c $p "$f"; tail -c +$((p + 2)) "$f"; } > "$tmp/q2.nyx"
            for q in "$tmp/q1.nyx" "$tmp/q2.nyx"; do
                total=$((total + 1))
                "$NYX" ir "$q" > /dev/null 2> "$tmp/err"; ec=$?
                if [ $ec -eq 0 ] || { [ $ec -eq 1 ] && grep -q "erro" "$tmp/err"; }; then limpos=$((limpos + 1)); else
                    quebrou=$((quebrou + 1)); cp "$q" "$tmp/quebrou_$quebrou.nyx"
                    echo "- QUEBROU (código $ec) com $f cortado em $p: $(head -c 200 "$tmp/err")"
                fi
            done
        done
    done
    echo "Programas quebrados: $total testados, $limpos tratados com mensagem, $quebrou quebraram o compilador"
    ruim=$((ruim + quebrou)); ok=$((ok + limpos))
    echo
    # Execução repetida: o mesmo programa 100 vezes tem que dar sempre a
    # mesma saída (o hash dos dicionários muda a cada execução).
    "$NYX" build ../palavras.nyx -o "$tmp/rep$EXE" 2>/dev/null
    local primeira diferentes=0
    primeira=$("$tmp/rep$EXE" | tr -d '\r')
    for ((i = 0; i < 100; i++)); do
        [ "$("$tmp/rep$EXE" | tr -d '\r')" == "$primeira" ] || diferentes=$((diferentes + 1))
    done
    echo "Execução repetida (palavras, 100 vezes): $diferentes saídas diferentes"
    [ $diferentes -eq 0 ] && ok=$((ok + 1)) || ruim=$((ruim + 1))
    echo
    echo "$ok passaram, $ruim falharam"
    echo
    falhas=$((falhas + ruim))
}

# Compila e roda $tmp/x.nyx; a saída tem que ser $2, ou a compilação parar
# com mensagem.
conta_expr() {
    local nome=$1 esperado=$2 t0 ms ec got
    t0=$(agora)
    "$NYX" build "$tmp/x.nyx" -o "$tmp/x$EXE" 2> "$tmp/err"; ec=$?; ms=$(ms_desde "$t0")
    if [ $ec -eq 0 ]; then
        got=$("$tmp/x$EXE" 2>&1 | tr -d '\r')
        if [ "$got" == "$esperado" ]; then echo "- $nome: compila em $ms ms e dá $got"; else
            echo "- $nome: SAÍDA ERRADA ($got)"; falhas=$((falhas + 1)); fi
    elif [ $ec -eq 1 ] && grep -q "erro" "$tmp/err"; then
        echo "- $nome: recusado com mensagem: $(head -1 "$tmp/err" | tr -d '\r' | sed 's/^.*\.nyx://')"
    else
        echo "- $nome: QUEBROU O COMPILADOR (código $ec): $(head -c 200 "$tmp/err" | tr -d '\r')"
        falhas=$((falhas + 1))
    fi
}

for parte in $partes; do
    case $parte in
    basico | desempenho | compilador | estresse) $parte ;;
    *) echo "parte desconhecida: $parte (use basico, desempenho, compilador ou estresse)"; exit 2 ;;
    esac
done
echo "Falhas: $falhas"
[ $falhas -eq 0 ]
