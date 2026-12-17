# Compilador da Nyx escrito em Nyx

Aqui fica o compilador da Nyx escrito na própria Nyx. O objetivo é que ele
compile a si mesmo (self-hosting). Enquanto isso não acontece, quem compila
estes arquivos é o compilador em Rust, que fica em [`lang/`](../lang).

Cada parte é feita na mesma ordem do compilador em Rust e conferida contra
ele. Uma parte só está pronta quando dá exatamente o mesmo resultado que a
versão em Rust.

| Parte   | Arquivo        | Situação |
|---------|----------------|----------|
| Erros   | `erros.nyx`    | pronto: mesma mensagem de erro que o Rust |
| Lexer   | `lexer.nyx`    | pronto: mesmos tokens que `lang/src/lexer.rs` |
| Árvore  | `ast.nyx`      | pronto: a mesma árvore de `lang/src/ast.rs` |
| Parser  | `parser.nyx`   | pronto: mesma árvore que `lang/src/parser.rs` |
| Checker | —              | próximo |
| Codegen | —              | depois |

## Como testar

```sh
cd lang && cargo build --release && cd ..
bash compilador/testes/compara_tokens.sh
bash compilador/testes/compara_arvores.sh
```

O script compila `tokens.nyx` com o compilador em Rust. Depois roda os dois
lexers em todos os `.nyx` do repositório e compara as saídas, inclusive as
mensagens de erro. Os arquivos em `testes/lexer/` cobrem os erros do lexer e
os casos difíceis, como o maior `int`, todos os sinais e nomes com acento.
O CI roda esse script em todo pull request.

`compara_arvores.sh` faz o mesmo com o parser. Ele compara a árvore que
`arvore.nyx` imprime com a de `nyx ast`, e os arquivos em `testes/parser/`
cobrem os erros do parser e toda a sintaxe.

Os dois comandos do compilador em Rust que servem para conferir:

- `nyx tokens arquivo.nyx` mostra os tokens, um por linha:
  `linha:coluna tipo [valor]`.
- `nyx ast arquivo.nyx` mostra a árvore de um arquivo só, sem seguir os
  `import`. Cada comando fica numa linha, e as expressões ficam entre
  parênteses, com a posição de cada uma: `(+@3:7 (var@3:5 x) (int@3:9 1))`.
