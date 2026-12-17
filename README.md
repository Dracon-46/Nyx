# Nyx

[![CI](https://github.com/Dracon-46/Nyx/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Dracon-46/Nyx/actions/workflows/ci.yml)
[![Licença: Apache 2.0](https://img.shields.io/badge/licen%C3%A7a-Apache%202.0-blue.svg)](LICENSE)

Projeto em três etapas, cada uma construída em cima da anterior:

1. **Nyx** (`lang/`): uma linguagem de programação simples de escrever, como
   Python, mas compilada para código de máquina nativo, mais rápida que o C.
2. **NyxOS** (`os/`, próxima etapa): um sistema operacional escrito em Nyx,
   rápido, versátil e voltado para IA.
3. **IA** (`ai/`, etapa final): uma IA escrita em Nyx e feita para rodar no NyxOS.

## Estado atual: Nyx v0

O compilador funciona de ponta a ponta:

```
código .nyx → leitor → parser → verificador de tipos → LLVM IR → clang → executável nativo
```

```nyx
func fatorial(n: int) -> int:
    if n <= 1:
        return 1
    return n * fatorial(n - 1)

idade = 30            # tipo deduzido
altura: float = 1.75    # tipo declarado
print("10! =", fatorial(10), "altura:", altura)
```

- Blocos por **indentação** (como Python) **ou por chaves** (como C), à escolha.
- Tipos **deduzidos** (`x = 3`) ou **declarados** (`x: int = 3`).
- Tipos: `int`, `float`, `bool`, `str`. Funções, `if/elif/else`, `while`,
  `break/continue`, `and/or/not` com curto-circuito.
- Erros de compilação apontam linha e coluna.

A especificação completa está em [`lang/docs/SPEC.md`](lang/docs/SPEC.md).

### Velocidade

Fibonacci recursivo, `fib(40)` (cerca de 330 milhões de chamadas no algoritmo
ingênuo), no Windows, melhor de 9 execuções, contando ~15 ms para abrir o processo:

| Linguagem          | Tempo   |
|--------------------|---------|
| **Nyx v0**         | ~24 ms  |
| Rust (`rustc -O`)  | ~218 ms |
| C (`clang -O2`)    | ~276 ms |

A diferença vem do **inlining recursivo**: o compilador da Nyx cola uma cópia de
cada função recursiva dentro dela mesma. Como `fib` não tem efeitos colaterais, o
LLVM ainda junta as chamadas repetidas: `fib(n) = fib(n-2) + 2·fib(n-3) + fib(n-4)`.
O clang e o rustc não colam funções recursivas dentro delas mesmas. Em código sem
recursão, a Nyx gera a mesma máquina que o C.

Os arquivos estão em `lang/bench/` (com `fib(35)`; troque por 40 para repetir a medição).

## Como usar

Requisitos: [Rust](https://rustup.rs) e `clang` (LLVM).

```bash
cd lang
cargo build --release
./target/release/nyx run examples/ola.nyx      # compila e executa
./target/release/nyx run prog.nyx a b         # passa 'a' e 'b' para args()
./target/release/nyx build examples/ola.nyx -o ola   # gera o executável
./target/release/nyx ir examples/ola.nyx       # mostra o LLVM IR gerado
./target/release/nyx tokens examples/ola.nyx   # mostra os tokens do lexer
tests/run_tests.sh                             # roda os testes
```

## Estrutura

```
lang/
  src/lexer.rs     leitor: texto → tokens (indentação e chaves)
  src/parser.rs    parser: tokens → árvore do programa
  src/checker.rs   verificador: deduz e confere os tipos
  src/codegen.rs   gerador: árvore → LLVM IR
  src/main.rs      comandos run / build / ir
  runtime/         funções básicas (impressão), em C por enquanto
  docs/SPEC.md     especificação da linguagem
  examples/        programas de exemplo
  tests/           testes (ok/ devem rodar, err/ devem dar erro)
  bench/           comparação de velocidade
```

## Próximos passos da linguagem

Listas e arrays, structs, strings dinâmicas, módulos, ponteiros e acesso direto
à memória, assembly embutido, chamada de funções C, e compilação sem sistema
operacional por baixo, que é o que o NyxOS vai precisar.

## Contribuindo

Veja [CONTRIBUTING.md](CONTRIBUTING.md): toda mudança entra por pull request na
`main`, com CI no Linux e no Windows. Falhas de segurança:
[SECURITY.md](SECURITY.md).

## Licença

[Apache 2.0](LICENSE).
