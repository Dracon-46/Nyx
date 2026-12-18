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

O lema é ser **mais rápida que C**, com todas as conferências de segurança
ligadas. Treze programas, cada um escrito em Nyx e em C, no mesmo
algoritmo (Windows, clang 23, menor tempo de CPU de 5 execuções, em ms; o
tempo de abrir o processo, que no Windows passa de 200 ms de espera, fica de
fora):

| Programa    | O que mede                          | C -O2 | C native | Nyx     |
|-------------|-------------------------------------|------:|---------:|--------:|
| `fib`       | recursão (`fib(40)`)                |   262 |      262 |  **12** |
| `arvores`   | alocar árvores binárias             |   124 |      117 |  **25** |
| `laco`      | laço com conta simples              |    98 |       64 |  **61** |
| `crivo`     | crivo de Eratóstenes (50 milhões)   |   332 |      326 | **326** |
| `matriz`    | multiplicar matrizes de float       |    17 |       14 |  **14** |
| `fannkuch`  | permutações em listas pequenas      |   149 |      156 |     158 |
| `mandel`    | Mandelbrot (float)                  |   222 |      113 |     120 |
| `quicksort` | ordenar 3 milhões de ints           |   240 |      225 |     242 |
| `espectral` | spectral-norm (float, funções)      |   154 |      154 |     156 |
| `textos`    | juntar textos e percorrer letras    |    20 |       19 |      22 |
| `collatz`   | desvios difíceis de prever          |   419 |      420 | **405** |
| `dict_int`  | dicionário com chaves int           |    71 |       73 |  **50** |
| `palavras`  | dicionário com chaves de texto      |    23 |       22 |      24 |

Em negrito, onde a Nyx já é mais rápida. As linhas de baixo são o trabalho
que falta. Os dicionários da Nyx usam um hash com chave secreta sorteada a
cada execução e passam para o SipHash se uma busca for longe demais; assim
ninguém consegue escolher chaves que colidem (ataque HashDoS). O C do teste
usa um hash simples, sem essa proteção.
Em `arvores`, a vantagem ainda não é justa: a Nyx não devolve memória
(falta o gerenciamento de memória), e o C libera cada árvore depois de usar.

De onde vem a vantagem:
- **inlining recursivo**: o compilador cola uma cópia de cada função recursiva
  dentro dela mesma, e o LLVM junta as chamadas repetidas de `fib`;
- **laço rápido**: antes de um laço, a Nyx confere de uma vez só que nenhum
  índice sai da lista e nenhuma conta estoura, e roda uma cópia do laço sem
  conferências; se a conferência falhar, roda o laço normal, que para com o
  erro na linha certa;
- **marcas de memória** (TBAA): o LLVM sabe que o tamanho de uma lista e os
  itens dela nunca ocupam o mesmo lugar.
- **leitura adiantada** (prefetch): num laço que procura `d[f(i)]` num
  dicionário grande, cada volta já pede à memória o que as buscas de 20 e 40
  voltas à frente vão ler, e elas não esperam a memória (`dict_int`).

Para repetir: `bash lang/bench/roda.sh` (ou `roda.sh crivo fib` para alguns).
Para ver em escala, `bash lang/bench/pesado.sh` roda os mesmos programas com
números bem maiores (uns 20 segundos cada no C).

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
