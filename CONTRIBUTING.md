# Como contribuir

## Fluxo de trabalho

A branch `main` é protegida: ninguém faz push direto nela. Toda mudança segue
este caminho:

1. Crie uma branch curta a partir da `main`, com um prefixo que diga o tipo:
   - `feat/` recurso novo (ex.: `feat/parametros-sem-tipo`)
   - `fix/` correção de bug
   - `docs/` só documentação
   - `chore/`, `ci/`, `refactor/`, `test/`, `perf/`
2. Faça commits pequenos, cada um com uma ideia.
3. Abra um pull request para a `main`. O título segue o
   [Conventional Commits](https://www.conventionalcommits.org/pt-br/), em
   português depois do prefixo: `feat: parâmetros sem tipo`.
4. O CI precisa passar: formatação, lint e os testes no Linux e no Windows.
5. O merge é feito por *squash*: o PR inteiro vira um commit só na `main`,
   com o título do PR.

## Preparar o ambiente

Requisitos: [Rust](https://rustup.rs) estável e o `clang` do
[LLVM](https://releases.llvm.org/).

```bash
cd lang
cargo build --release
bash tests/run_tests.sh
```

## Antes de abrir o PR

```bash
cd lang
cargo fmt
cargo clippy --release --all-targets -- -D warnings
bash tests/run_tests.sh
```

## Testes

- `lang/tests/ok/nome.nyx` precisa compilar, rodar e imprimir exatamente o
  conteúdo de `lang/tests/ok/nome.out`.
- `lang/tests/err/nome.nyx` precisa dar erro de compilação.
- `lang/tests/falha/nome.nyx` precisa compilar e parar com erro durante a
  execução; a última linha de erro tem que ser igual a `lang/tests/falha/nome.erro`.
- Arquivos importados pelos testes ficam em `modulos/`, dentro da pasta da
  categoria (`lang/tests/ok/modulos/`...). Eles não rodam sozinhos como teste.

Toda mudança na linguagem vem com pelo menos um teste novo e com a
`lang/docs/SPEC.md` atualizada.

## Versões

O projeto segue o [Versionamento Semântico](https://semver.org/lang/pt-BR/).
Uma tag `vX.Y.Z` na `main` dispara o workflow de release, que publica os
executáveis para Linux e Windows.
