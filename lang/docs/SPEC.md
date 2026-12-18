# Nyx — Especificação v0

Nyx é uma linguagem compilada com escrita simples, no estilo de Python, que gera
código de máquina nativo via LLVM. Esta é a versão 0: o núcleo mínimo para a
linguagem funcionar de ponta a ponta. Ela vai crescer junto com o NyxOS.

## Princípios

1. **Fácil de ler:** `x = 3` basta. O compilador deduz o tipo.
2. **Rápida:** nada é interpretado. Cada operação vira instruções de máquina.
3. **Versátil:** o mesmo código serve para um script simples e, nas próximas
   versões, para o núcleo de um sistema operacional (acesso a memória e assembly
   só quando pedido explicitamente).
4. **Segura:** nenhuma operação tem resultado indefinido. O que daria errado em
   silêncio em C (índice fora da lista, conta que estoura, divisão por zero)
   para o programa com a linha do erro. Veja [Segurança](#segurança).

## Comentários

```nyx
# tudo depois de # até o fim da linha é ignorado
```

## Tipos

| Tipo    | O que guarda                        | Exemplo          |
|---------|-------------------------------------|------------------|
| `int`   | inteiro de 64 bits com sinal        | `42`, `-7`       |
| `float` | número com casas decimais (64 bits) | `3.14`, `1.0`    |
| `bool`  | verdadeiro ou falso                 | `true`, `false`  |
| `str`   | texto UTF-8 (veja [Textos](#textos)) | `"olá"`          |
| `list[T]` | lista de itens do tipo T (veja [Listas](#listas)) | `[1, 2, 3]` |
| `dict[K, V]` | chave -> valor (veja [Dicionários](#dicionários)) | `{"a": 1}` |
| struct  | campos com nome (veja [Structs](#structs)) | `Ponto(1, 2)` |
| enum    | uma entre várias variantes (veja [Enums e match](#enums-e-match)) | `Token.Mais` |

Não existe conversão automática entre `int` e `float`. Para converter:
`float(x)` e `int(y)` (este último corta as casas decimais).

## Variáveis

Nomes começam com letra, `_` ou qualquer caractere fora do ASCII (`ação`,
`π`), e continuam com esses ou com dígitos.

Duas formas, à escolha de quem escreve:

```nyx
idade = 30            # tipo deduzido: int
altura: float = 1.75    # tipo definido por você
```

- A primeira atribuição cria a variável. As seguintes só podem guardar valores
  do mesmo tipo.
- O escopo é a função inteira (como em Python): uma variável criada dentro de um
  `if` continua valendo depois dele, **se** recebeu valor em todos os caminhos.
- Ler uma variável que pode não ter valor naquele ponto é erro de compilação
  (no Python seria um erro só quando o programa rodasse):

  ```nyx
  if n > 0:
      s = "positivo"
  else:
      s = "outro"
  print(s)        # ok: s recebe valor nos dois caminhos

  if n > 0:
      t = "positivo"
  print(t)        # erro: t pode não ter recebido valor aqui
  ```

  Ramos que saem com `return`, `break`, `continue` ou `exit()` não contam. O
  corpo de um `while` pode rodar 0 vezes, então o que ele atribui não vale
  depois do laço. Um `match` que cobre todos os casos vale como `if` com `else`.

## Blocos: indentação ou chaves

Os dois estilos são aceitos. O recomendado é a indentação.

```nyx
if x > 0:
    print("positivo")
else:
    print("não positivo")
```

```nyx
if x > 0 {
    print("positivo")
} else {
    print("não positivo")
}
```

Regra: depois de `if`, `elif`, `else`, `while` e `func`, se vier `:` o bloco é
definido pela indentação; se vier `{`, o bloco vai até o `}` correspondente.
Dentro de um bloco com chaves, os blocos internos também usam chaves.
Dentro de chaves, comandos podem ser separados por quebra de linha ou `;`.

## Operadores

| Categoria   | Operadores                                              |
|-------------|---------------------------------------------------------|
| Aritméticos | `+  -  *  /  //  ///  %  **`                            |
| Bit a bit   | `&  \|  ^  ~  <<  >>` (só `int`)                        |
| Comparação  | `==  !=  <  <=  >  >=`                                  |
| Lógicos     | `and  or  not`                                          |
| Atribuição  | `=  +=  -=  *=  /=  //=  ///=  %=  **=  &=  \|=  ^=  <<=  >>=` |

### As três divisões

| Operador | O que faz                                   | Exemplos                              |
|----------|---------------------------------------------|---------------------------------------|
| `/`      | entre `int`, corta as casas; entre `float`, divide normal | `7 / 2` = 3, `-7 / 2` = -3, `7.0 / 2.0` = 3.5 |
| `//`     | arredonda para baixo                        | `7 // 2` = 3, `-7 // 2` = -4, `-7.5 // 2.0` = -4.0 |
| `///`    | sempre dá `float`; aceita `int` e `float` misturados | `7 /// 2` = 3.5, `1 /// 4` = 0.25 |

`%` é o resto que acompanha o `/`: `-7 % 2` = -1.

### Outras regras

- `**` agrupa da direita para a esquerda (`2 ** 3 ** 2` = 512) e vem antes do
  sinal (`-2 ** 2` = -4). Entre `int`, expoente negativo dá 0, a não ser com
  base 1 ou -1.
- `<<` e `>>` deslocam de 0 a 63 bits; outra quantidade para o programa.
  `>>` mantém o sinal: `-16 >> 2` = -4.
- Contas com `int` que não cabem em 64 bits (de -9223372036854775808 a
  9223372036854775807) param o programa com "estouro de int", em vez de dar um
  número errado. Vale para `+ - * / // % ** <<` e para o `-x`.
- Dividir `int` por zero (`/`, `//` ou `%`) para o programa. Com `float`, o
  resultado segue o padrão IEEE: `1.0 / 0.0` é `inf` e `0.0 / 0.0` é `nan`.
- Com `float`, `a * b + c` (e `a * b - c`) pode virar uma instrução só do
  processador (FMA), que multiplica e soma com um arredondamento só, em vez
  de dois. O resultado fica igual ou mais perto do exato, mas pode mudar no
  último dígito de uma máquina para outra (com e sem FMA, ou com
  `--portatil`). O C faz o mesmo por padrão.
- `x += 1` é o mesmo que `x = x + 1`, e vale igual para os outros compostos.
- `and` e `or` só avaliam o lado direito quando necessário.

Precedência, da mais fraca para a mais forte:
`or`, `and`, `not`, comparações (`== != < <= > >= in not in`), `|`, `^`, `&`, `<< >>`, `+ -`,
`* / // /// %`, `-x ~x`, `**`.

## Controle de fluxo

```nyx
if nota >= 7:
    print("aprovado")
elif nota >= 5:
    print("recuperação")
else:
    print("reprovado")

i = 0
while i < 10:
    i = i + 1
    if i == 3:
        continue
    if i == 8:
        break

for x in [10, 20, 30]:      # cada item da lista
    print(x)
for i in range(5):          # 0, 1, 2, 3, 4
    print(i)
for i in range(10, 0, -2):  # range(início, fim, passo): 10, 8, 6, 4, 2
    print(i)
for c in "abc":             # cada byte do texto, como texto de 1 byte
    print(c)
for nome in idades:         # cada chave do dicionário, em ordem
    print(nome)

if x > 0:
    pass                    # pass: não faz nada
```

- `range()` não cria lista: vira um contador, tão rápido quanto o `while`.
  Só pode ser usado num `for`. Passo 0 para o programa com erro.
- Mudar a variável do `for` dentro do corpo não muda a contagem.
- O `for` lê o tamanho da lista a cada volta: itens adicionados durante o
  laço também são visitados (como no Python).
- `continue` pula para a próxima volta; `break` sai do laço.
- Como no `while`, o corpo pode rodar 0 vezes: a variável do `for` não tem
  valor garantido depois do laço.

## Funções

```nyx
func soma(a: int, b: int) -> int:
    return a + b

func dobro(x: float):          # tipo de retorno deduzido: float
    return x * 2.0

func saudar():               # sem retorno
    print("oi")

func maior(a, b):            # parâmetros sem tipo: a função é genérica
    if a > b:
        return a
    return b

print(maior(3, 7))           # usa maior<int,int>
print(maior(2.5, 1.0))       # usa maior<float,float>
```

- O tipo dos parâmetros é opcional. Uma função com algum parâmetro sem tipo é
  **genérica**: para cada combinação de tipos usada nas chamadas, o compilador
  gera uma cópia própria (`maior<int,int>`, `maior<float,float>`). Cada cópia é
  tão rápida quanto uma função com os tipos escritos, porque nada é decidido
  durante a execução.
- Uma função genérica só é verificada quando é chamada, e os erros apontam a
  linha dentro dela (ex.: `maior("a", 1)` dá erro em `a > b`).
- O tipo de retorno é opcional: se omitido, é deduzido dos `return`.
- Funções recursivas que devolvem um valor precisam declarar o tipo de retorno
  (`-> int`). As que não devolvem nada (nenhum `return valor`) não precisam.
- Funções são definidas no nível de cima do arquivo.

## Programa

Os comandos fora de funções formam o programa principal e rodam em ordem, como
em um script Python. Na v0, funções não enxergam variáveis do programa
principal.

### Vários arquivos: import

```nyx
import lexer            # carrega lexer.nyx
import util.textos      # carrega util/textos.nyx
```

- Como no Python, os caminhos partem da pasta do arquivo principal, seja qual
  for o arquivo que tem o `import`.
- Cada arquivo entra uma vez só, mesmo que vários arquivos o importem.
- As funções, structs e enums de todos os arquivos ficam juntas, num espaço
  de nomes só: dois arquivos não podem definir o mesmo nome.
- Um arquivo importado só pode ter `func`, `struct`, `enum` e `import`; os
  comandos soltos ficam no arquivo principal.
- `import` só aparece no nível de fora, nunca dentro de blocos.
- Erros mostram o arquivo certo, também durante a execução:
  `erro em lista.nyx, linha 3: índice 2 fora da lista de tamanho 2`.

## Textos

Um texto é um par (endereço, tamanho), como em Rust e Go: saber o tamanho é
instantâneo, e um pedaço aponta para dentro do texto original, sem copiar.
Os bytes são UTF-8, e tamanho e posições contam **bytes**: `"á"` ocupa 2.

```nyx
s = "Nyx rápida"
len(s)          # 11
s[0]            # "N"       (texto de 1 byte)
s[-1]           # "a"       (número fixo negativo conta do fim)
s[0:3]          # "Nyx"     (pedaço, como no Python)
s[4:]           # "rápida"
s[:3]           # "Nyx"
"ab" + "cd"     # "abcd"
s += "!"        # junta no fim
"ab" < "abc"    # true      (ordem alfabética por bytes)
```

- Índice fora do texto para o programa: `erro na linha 3: índice 3 fora do
  texto de tamanho 3`.
- Só um número fixo negativo escrito no código (`s[-1]`, `s[-2]`) conta do
  fim. Um índice calculado que dá negativo (`s[i - 1]` com `i` = 0) é erro,
  como qualquer outro índice fora do texto: contar do fim esconderia o bug. Pedaços nunca dão erro: os limites são ajustados ao
  texto, como no Python.
- `"ab" in s` diz se um texto aparece dentro do outro.
- Juntar textos cria memória nova. Na v0, essa memória não é liberada.

## Listas

Uma lista guarda itens do mesmo tipo, lado a lado na memória. O tipo se
escreve `list[int]`, `list[str]`, `list[list[float]]`...

```nyx
l = [10, 20, 30]        # list[int]
len(l)                  # 3
l[0]                    # 10
l[-1]                   # 30      (número fixo negativo conta do fim)
l[1] = 25               # troca um item
l[0] += 5               # conta num item
l.append(40)            # põe no fim
l.pop()                 # tira e devolve o último (40)
print(l)                # [15, 25, 30]
nomes: list[str] = []   # lista vazia precisa do tipo
```

- **Compartilhada, como no Python:** `b = a` faz `b` e `a` serem a mesma lista;
  `b.append(1)` aparece nas duas. Passar uma lista para uma função também.
- Índice fora da lista ou `pop()` numa lista vazia param o programa com a
  linha do erro.
- Como nos textos, só um número fixo negativo (`l[-1]`) conta do fim; um
  índice calculado que dá negativo é erro.
- `print` mostra textos dentro de listas entre aspas: `['Ana', 'Bia']`.
- A lista cresce dobrando de capacidade, então `append` custa, na média, uma
  cópia de item só. Na v0, a memória das listas não é liberada.
- `x in l` diz se o item está na lista (`x not in l`, o contrário).
- Ainda não existem pedaços de lista (`l[1:3]`) nem `==` entre listas.

## Dicionários

Um dicionário liga chaves a valores. As chaves são `int` ou `str`, e a ordem
das chaves é a ordem em que entraram, como no Python.

```nyx
idades = {"Ana": 30, "Bia": 25}     # dict[str, int]
idades["Ana"]                       # 30
idades["Caio"] = 41                 # chave nova
idades["Ana"] += 1                  # muda um valor
"Bia" in idades                     # true   (not in: o contrário)
idades.get("Zé", -1)                # -1     (padrão se a chave não existe)
idades.keys()                       # ['Ana', 'Bia', 'Caio']
idades.values()                     # [31, 25, 41]
len(idades)                         # 3
vazio: dict[str, int] = {}          # dicionário vazio precisa do tipo
```

- Ler uma chave que não existe para o programa:
  `erro na linha 2: a chave "b" não existe no dicionário`.
- Compartilhado, como as listas: `b = a` é o mesmo dicionário.
- O literal pode ocupar várias linhas.
- Por dentro: tabela hash com as entradas em ordem de inserção, como o
  dicionário do Python.

## Structs

Uma struct junta valores com nome. Ela é definida no nível de fora, com um
campo por linha (ou entre chaves, separados por `;`):

```nyx
struct Ponto:
    x: int
    y: int

struct Pessoa { nome: str; idade: int }

p = Ponto(1, 2)         # um valor por campo, na ordem dos campos
p.x                     # 1
p.x = 10                # troca um campo
p.y += 5                # conta num campo
print(p)                # Ponto(x=10, y=7)
```

- **Compartilhada, como as listas:** `q = p` faz `q` e `p` serem a mesma struct.
- Os campos podem ser de qualquer tipo, inclusive listas e outras structs.
  Uma struct pode se referir a ela mesma através de uma lista, o que permite
  montar árvores:

  ```nyx
  struct No:
      valor: int
      filhos: list[No]
  ```
- Ainda não existem métodos em structs, valores padrão nem `==` entre structs.

## Enums e match

Um enum é um valor que é **uma** entre várias variantes. Cada variante pode
guardar campos (como no Rust):

```nyx
enum Token:
    Numero(valor: int)
    Nome(texto: str)
    Mais

t = Token.Numero(3)     # variante com campos
m = Token.Mais          # variante sem campos
print(t)                # Token.Numero(valor=3)
```

Os campos de um enum são lidos com `match`, que testa os `case` em ordem e
roda o primeiro que combinar (como no Python 3.10):

```nyx
match t:
    case Token.Numero(v):           # v recebe o campo valor
        print(v)
    case Token.Nome(_):             # _ ignora o campo
        print("nome")
    case Token.Mais:
        print("+")
```

- Com um enum, o `match` precisa cobrir **todas** as variantes ou ter um
  `case _` no fim. Esquecer um caso é erro de compilação:
  `o match não cobre Token.Mais (escreva esses casos ou um 'case _')`.
- `match` também funciona com `int`, `str` e `bool`, e `|` junta padrões:

  ```nyx
  match c:
      case "a" | "e" | "i" | "o" | "u":
          print("vogal")
      case _:
          print("outra")
  ```
- Um enum pode guardar ele mesmo, o que permite árvores:
  `Soma(a: Expr, b: Expr)`.
- Variantes sem campos não usam memória nova: são uma constante só. O
  `match` vira um salto direto para o caso certo (`switch`).

## Funções embutidas

| Função       | O que faz                                                    |
|--------------|--------------------------------------------------------------|
| `print(...)` | calcula todos os valores e depois os mostra, separados por espaço, e pula linha |
| `int(x)`     | `float` → `int` (corta as casas) ou `str` → `int` (`int("42")`) |
| `float(x)`   | `int` → `float` ou `str` → `float` (`float("2.5")`)          |
| `str(x)`     | `int`, `float` ou `bool` → `str` (`str(42)` = `"42"`)        |
| `len(x)`     | tamanho do texto em bytes, ou quantos itens a lista ou o dicionário tem |
| `ord(c)`     | código Unicode de um caractere (`ord("A")` = 65)             |
| `chr(n)`     | caractere de um código Unicode (`chr(65)` = `"A"`)           |
| `sqrt(x)`    | raiz quadrada de um `float` (`sqrt(2.0)` = 1.4142135623730951); de um negativo dá `nan` |
| `byte(t, i)` | o byte na posição `i` do texto, de 0 a 255 (`byte("A", 0)` = 65), sem criar texto novo |
| `read_file(caminho)` | o arquivo inteiro, como `str`                        |
| `write_file(caminho, texto)` | cria ou substitui o arquivo com o texto      |
| `args()`     | argumentos da linha de comando (`list[str]`), sem o nome do programa |
| `run(comando)` | roda um comando no terminal do sistema e devolve o código de saída (veja [Segurança](#segurança)) |
| `exit(codigo)` | encerra o programa com esse código (0 = deu certo)         |

`int("12a")`, `chr(-1)`, `ord("ab")`, `byte("ab", 5)` e `read_file` de um arquivo que não
existe param o programa com a linha do erro.

Com `nyx run`, o que vem depois do arquivo vai para o programa:
`nyx run conta.nyx 1 2` faz `args()` valer `['1', '2']`. Argumentos,
caminhos e comandos são UTF-8 em todos os sistemas (no Windows, o runtime
converte de e para o UTF-16 do sistema).

## Segurança

A Nyx não deixa um programa fazer algo que não foi escrito nele. Tudo que em
C teria resultado indefinido (e poderia ser explorado por quem controla a
entrada do programa) para o programa com uma mensagem e o código de saída 1:

- **Memória:** índices de textos e listas são conferidos; não existe ponteiro
  solto nem memória liberada duas vezes (na v0 a memória não é liberada).
  Falta de memória para o programa.
- **Valores:** toda variável tem valor antes de ser usada, e uma função que
  devolve um valor não pode chegar ao fim sem `return` (erros de compilação).
- **Contas:** estouro de `int`, divisão por zero, deslocamento fora de 0 a 63
  e `int(x)` de um `float` que não cabe (ou `nan`) param o programa.
- **Pilha:** recursão funda demais para o programa com "a pilha estourou".
- **Dicionários:** o hash das chaves (SipHash-1-3) usa uma chave secreta
  sorteada a cada execução. Quem escolhe as chaves (lidas de um arquivo, por
  exemplo) não consegue fazer todas caírem no mesmo lugar da tabela e deixar
  o programa lento (ataque HashDoS). A ordem dos itens continua sendo a de
  inserção.
- **Textos de fora:** caminhos e comandos com o caractere `\0` são recusados
  (ele cortaria o texto: `"a.txt\0.png"` abriria `a.txt`). Textos que
  aparecem em mensagens de erro têm os caracteres de controle escapados, para
  não mandarem comandos ao terminal.
- **Executável:** o clang gera o programa com proteção da pilha e, no Linux,
  com PIE, RELRO, pilha não executável e proteção contra saltos (CET). No
  Windows, ASLR e DEP já vêm ligados.

Cuidado com `run(comando)`: o comando passa pelo terminal do sistema (`sh` no
Linux e no macOS, `cmd` no Windows). Montar o comando com um texto vindo de
fora (`run("cat " + nome)`) deixa quem escolhe o texto rodar outros comandos
(`nome = "x; rm -rf ~"`). Use `run` só com comandos que o programa controla.

## Fora da v0 (próximas versões)

Liberação de memória, módulos, ponteiros e acesso direto
à memória, assembly embutido, chamada de funções C (FFI), concorrência, e
compilação sem sistema operacional por baixo (para o NyxOS).
