## O que muda

<!-- Uma ou duas frases: o que este PR faz e por quê. -->

## Como testar

<!-- Comandos ou programas .nyx que mostram a mudança funcionando. -->

```bash
cd lang
cargo build --release
bash tests/run_tests.sh
```

## Checklist

- [ ] Testes novos em `lang/tests/ok/` ou `lang/tests/err/` para o que mudou
- [ ] `cargo fmt` e `cargo clippy -- -D warnings` sem avisos
- [ ] `lang/docs/SPEC.md` atualizada, se a linguagem mudou
- [ ] Título no formato Conventional Commits (`feat: ...`, `fix: ...`, `chore: ...`)
