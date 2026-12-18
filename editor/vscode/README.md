# Nyx para o VS Code

Extensão do VS Code para a linguagem [Nyx](../../lang/docs/SPEC.md).

## O que faz

- **Cores:** comentários, textos (com os escapes `\n \t \\ \" \0` e os
  f-textos `f"olá {nome}"`, com a expressão entre chaves colorida como
  código), números (`1_000_000`, `3.14`, `1e9`, `2.5e-3`), palavras-chave,
  `true`/`false`, tipos (`int`, `float`, `bool`, `str`, `list[T]`,
  `dict[K, V]`), funções embutidas (`print`, `len`, `range`, `sqrt`, `sin`,
  `random`...), o nome das funções, structs e enums que você define, os
  parâmetros, os campos, as variantes (`Token.Numero`) e os padrões dos
  `case` (`_`, `|`).
- **Editor:** `#` comenta a linha (`Ctrl+/`), fecha parênteses, colchetes,
  chaves e aspas, indenta sozinho depois de uma linha que termina em `:` ou
  `{`, volta um nível no `else:`/`elif` e depois de `return`, `break`,
  `continue` e `pass`, e dobra os blocos pela indentação. Arquivos `.nyx`
  usam 4 espaços (a Nyx não aceita tab).
- **Snippets:** `func`, `funcv` (sem retorno), `struct`, `enum`, `match`,
  `case`, `for`, `forr` (`for i in range(n)`), `forrange` (início, fim,
  passo), `while`, `if`, `ife` (if/else), `ifel` (if/elif/else), `elif`,
  `else`, `import`, `print`, `printf` (print com f-texto), `args`.
- **Erros no código:** ao abrir e ao salvar um `.nyx`, a extensão roda
  `nyx ir` no arquivo e sublinha em vermelho cada erro de compilação, na
  linha e coluna que o compilador apontou (os erros também aparecem no painel
  Problemas). Enquanto você digita, depois de uma pausa, ela confere uma
  cópia temporária do texto do editor. Um erro dentro de um arquivo
  importado aparece nesse arquivo.
- **Rodar e compilar:**
  - **Nyx: Rodar arquivo** (`Ctrl+F5`, ou o botão ▶ no canto do editor):
    salva o arquivo e roda `nyx run` no terminal "Nyx". Se o programa parar
    com um erro (`erro na linha 3: divisão por zero`), a linha fica marcada
    no editor até você mexer no arquivo. O que você digita no terminal vai
    para a entrada do programa; `Ctrl+C` para o programa.
  - **Nyx: Compilar arquivo** (`Ctrl+Shift+F5`): roda `nyx build` e gera o
    executável ao lado do arquivo (`programa.nyx` → `programa.exe` no
    Windows, `programa` no Linux e no macOS).
  - **Nyx: Conferir erros do arquivo**: roda a conferência na hora.

  Os atalhos só valem em arquivos `.nyx` e fora de uma depuração, então não
  atrapalham o `Ctrl+F5` das outras linguagens.

## Instalar

A extensão é JavaScript puro, sem passo de build: a pasta `editor/vscode`
já é a extensão.

**Opção 1: ligar a pasta** (as mudanças na pasta valem depois de recarregar
o VS Code com "Developer: Reload Window").

No Windows (PowerShell):

```powershell
New-Item -ItemType Junction -Path "$env:USERPROFILE\.vscode\extensions\nyx-lang.nyx-0.1.0" -Target "C:\dev\Nyx\editor\vscode"
```

No Linux e no macOS:

```sh
ln -s "$PWD/editor/vscode" ~/.vscode/extensions/nyx-lang.nyx-0.1.0
```

Também dá para copiar a pasta em vez de ligar. Depois, reinicie o VS Code.

**Opção 2: gerar um `.vsix`** (precisa do Node.js):

```sh
cd editor/vscode
npx @vscode/vsce package
code --install-extension nyx-0.1.0.vsix
```

**O compilador:** a extensão roda o `nyx`. Ou ele está no PATH, ou você
diz onde ele está na configuração `nyx.caminhoCompilador`. Rodar e compilar
também precisam do clang (LLVM) no PATH, como no terminal.

## Configurações

| Configuração | Padrão | O que faz |
|---|---|---|
| `nyx.caminhoCompilador` | `"nyx"` | Caminho do compilador. `"nyx"` procura no PATH. Aceita `~` e `${workspaceFolder}`, por exemplo `${workspaceFolder}/lang/target/release/nyx.exe`. |
| `nyx.diagnosticos.ativos` | `true` | Mostra os erros de compilação no editor. |
| `nyx.diagnosticos.aoDigitar` | `true` | Também confere enquanto você digita (senão, só ao abrir e ao salvar). |
| `nyx.diagnosticos.esperaMs` | `600` | Pausa, em milissegundos, depois da última tecla antes de conferir. |
| `nyx.salvarAntesDeRodar` | `true` | Salva o arquivo antes de rodar ou compilar. |

## Limitações

- Para conferir enquanto você digita, a extensão grava o texto do editor
  numa cópia temporária. Se o arquivo tem `import`, a cópia precisa ficar
  na mesma pasta dele (os imports partem dali) e aparece por um instante
  com o nome `.nyx-rascunho-...`; sem `import`, ela vai para a pasta
  temporária do sistema. Um arquivo novo, ainda sem nome, não enxerga os
  módulos que importa.
- O compilador para no primeiro erro, então aparece um erro de cada vez.
- As cores vêm de uma gramática TextMate, que olha uma linha de cada vez:
  ela não sabe o tipo das variáveis. O nome de um tipo seu só é colorido
  como tipo nas anotações (`p: Ponto`, parâmetros, campos, `-> Ponto`); numa
  chamada (`Ponto(1, 2)`) ele aparece como chamada de função. `Enum.Variante`
  é reconhecido quando os dois nomes começam com maiúscula.
- Funções embutidas só ficam coloridas quando chamadas (`time()`): uma
  variável chamada `time` continua sendo variável.
- O primeiro `case` depois de um `match` não volta um nível sozinho (a
  regra de indentação do VS Code não sabe distinguir o primeiro `case` dos
  outros).
- Erros de execução sem linha (como "a pilha estourou") aparecem só no
  terminal.

## Testes

Na pasta `testes/` (não vão para o `.vsix`):

```sh
cd editor/vscode
node testes/analise.test.js     # leitura das mensagens, com saídas reais do compilador
node testes/extensao.test.js    # a extensão inteira com um "vscode" falso e o compilador de verdade
# a gramática, com o motor de cores do VS Code (instale os pacotes fora do repositório):
#   npm install --prefix /tmp/nyx-teste vscode-textmate vscode-oniguruma
NYX_TESTE_MODULOS=/tmp/nyx-teste/node_modules node testes/gramatica.test.js
```
