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

## Comentários

```nyx
# tudo depois de # até o fim da linha é ignorado
```

## Tipos

| Tipo   | Apelido | O que guarda                      | Exemplo          |
|--------|---------|-----------------------------------|------------------|
| `i64`  | `int`   | inteiro de 64 bits com sinal      | `42`, `-7`       |
| `f64`  | `float` | número com casas decimais (64 bits) | `3.14`, `1.0`  |
| `bool` |         | verdadeiro ou falso               | `true`, `false`  |
| `str`  |         | texto (na v0, só literais)        | `"olá"`          |

Não existe conversão automática entre `i64` e `f64`. Para converter:
`float(x)` e `int(y)` (este último corta as casas decimais).

## Variáveis

Duas formas, à escolha de quem escreve:

```nyx
idade = 30            # tipo deduzido: i64
altura: f64 = 1.75    # tipo definido por você
```

- A primeira atribuição cria a variável. As seguintes só podem guardar valores
  do mesmo tipo.
- O escopo é a função inteira (como em Python): uma variável criada dentro de um
  `if` continua valendo depois dele.
- Ler uma variável antes de qualquer atribuição a ela é erro de compilação.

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

Regra: depois de `if`, `elif`, `else`, `while` e `fn`, se vier `:` o bloco é
definido pela indentação; se vier `{`, o bloco vai até o `}` correspondente.
Dentro de um bloco com chaves, os blocos internos também usam chaves.
Dentro de chaves, comandos podem ser separados por quebra de linha ou `;`.

## Operadores

| Categoria   | Operadores                       |
|-------------|----------------------------------|
| Aritméticos | `+  -  *  /  %`                  |
| Comparação  | `==  !=  <  <=  >  >=`           |
| Lógicos     | `and  or  not`                   |

`/` entre inteiros é divisão inteira. `and` e `or` só avaliam o lado direito
quando necessário.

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
```

## Funções

```nyx
fn soma(a: i64, b: i64) -> i64:
    return a + b

fn dobro(x: f64):          # tipo de retorno deduzido: f64
    return x * 2.0

fn saudar():               # sem retorno
    print("oi")
```

- Os parâmetros sempre têm tipo declarado.
- O tipo de retorno é opcional: se omitido, é deduzido dos `return`.
- Funções recursivas precisam declarar o tipo de retorno (`-> i64`).
- Funções são definidas no nível de cima do arquivo.

## Programa

Os comandos fora de funções formam o programa principal e rodam em ordem, como
em um script Python. Na v0, funções não enxergam variáveis do programa
principal.

## Funções embutidas

| Função       | O que faz                                              |
|--------------|--------------------------------------------------------|
| `print(...)` | mostra os valores separados por espaço e pula linha    |
| `int(x)`     | converte `f64` em `i64`                                |
| `float(x)`   | converte `i64` em `f64`                                |

## Fora da v0 (próximas versões)

Listas e arrays, structs, strings dinâmicas, módulos, ponteiros e acesso direto
à memória, assembly embutido, chamada de funções C (FFI), concorrência, e
compilação sem sistema operacional por baixo (para o NyxOS).
