# NyxOs

Projeto em três etapas, cada uma construída em cima da anterior:

1. **Nyx** (`lang/`): uma linguagem de programação simples de escrever, como
   Python, mas compilada para código de máquina nativo, rápida como C.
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

Fibonacci recursivo, `fib(35)` (cerca de 30 milhões de chamadas):

| Linguagem    | Tempo   |
|--------------|---------|
| Nyx v0       | ~25 ms  |
| C (clang -O2)| ~21 ms  |
| Python 3.13  | ~800 ms |

Os arquivos estão em `lang/bench/`.

## Como usar

Requisitos: [Rust](https://rustup.rs) e `clang` (LLVM).

```bash
cd lang
cargo build --release
./target/release/nyx run examples/ola.nyx      # compila e executa
./target/release/nyx build examples/ola.nyx -o ola   # gera o executável
./target/release/nyx ir examples/ola.nyx       # mostra o LLVM IR gerado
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
