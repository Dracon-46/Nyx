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
| Parser  | —              | próximo |
| Checker | —              | depois |
| Codegen | —              | depois |

## Como testar

```sh
cd lang && cargo build --release && cd ..
bash compilador/testes/compara_tokens.sh
```

O script compila `tokens.nyx` com o compilador em Rust. Depois roda os dois
lexers em todos os `.nyx` do repositório e compara as saídas, inclusive as
mensagens de erro. Os arquivos em `testes/lexer/` cobrem os erros do lexer e
os casos difíceis, como o maior `int`, todos os sinais e nomes com acento.
O CI roda esse script em todo pull request.

`nyx tokens arquivo.nyx` mostra os tokens que o lexer em Rust encontra, um
por linha: `linha:coluna tipo [valor]`.
