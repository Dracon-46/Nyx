# Segurança

## Versões com suporte

O projeto ainda está na versão 0.x. Só a `main` recebe correções.

## Como relatar uma falha

Não abra uma issue pública. Use o relato privado do GitHub:
[Security → Report a vulnerability](https://github.com/Dracon-46/Nyx/security/advisories/new).

Inclua o programa `.nyx` ou os passos que mostram o problema e o que um
atacante conseguiria fazer com ele. A resposta inicial vem em até 7 dias.

## O que conta como falha

A Nyx promete que nenhum programa faz algo que não foi escrito nele. A lista
das garantias está em [lang/docs/SPEC.md](lang/docs/SPEC.md#segurança).
Qualquer jeito de quebrar uma delas é uma falha de segurança, por exemplo:

- ler ou escrever memória fora de um texto, lista ou dicionário;
- uma conta com resultado indefinido no LLVM (o programa poderia fazer
  qualquer coisa) em vez de parar com erro;
- um programa compilado que trava, entra em laço sem fim ou acaba sem
  mensagem por causa de uma entrada escolhida por quem o usa.
