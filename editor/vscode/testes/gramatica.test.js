// Testa a gramática (syntaxes/nyx.tmLanguage.json) com o mesmo motor de
// cores do VS Code (vscode-textmate + vscode-oniguruma).
//
// Esses pacotes não fazem parte da extensão. Instale-os numa pasta fora do
// repositório e diga onde estão:
//
//   cd /tmp/nyx-teste && npm install vscode-textmate vscode-oniguruma
//   NYX_TESTE_MODULOS=/tmp/nyx-teste/node_modules node testes/gramatica.test.js
//
// Duas partes:
// 1. Casos escritos à mão: em cada linha, um pedaço do texto e o escopo que
//    ele precisa ter.
// 2. Todos os .nyx do repositório: um lexer pequeno (a mesma regra do
//    lang/src/lexer.rs para comentários, textos, números e palavras-chave)
//    acha cada um desses tokens, e o teste confere o escopo que a gramática
//    deu a ele. Também confere que nenhum arquivo válido tem "invalid".

'use strict';

const fs = require('fs');
const path = require('path');

const modulos = process.env.NYX_TESTE_MODULOS;
const exigir = (nome) => require(modulos ? require.resolve(nome, { paths: [modulos] }) : nome);
const vsctm = exigir('vscode-textmate');
const oniguruma = exigir('vscode-oniguruma');

const EXTENSAO = path.resolve(__dirname, '..');
const REPO = path.resolve(EXTENSAO, '..', '..');

async function carregarGramatica() {
  const wasm = fs.readFileSync(path.join(path.dirname(require.resolve('vscode-oniguruma', modulos ? { paths: [modulos] } : undefined)), 'onig.wasm'));
  await oniguruma.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
  const registro = new vsctm.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: (fontes) => new oniguruma.OnigScanner(fontes),
      createOnigString: (s) => new oniguruma.OnigString(s),
    }),
    loadGrammar: async (escopo) => {
      if (escopo !== 'source.nyx') {
        return null;
      }
      const arquivo = path.join(EXTENSAO, 'syntaxes', 'nyx.tmLanguage.json');
      return vsctm.parseRawGrammar(fs.readFileSync(arquivo, 'utf8'), arquivo);
    },
  });
  return registro.loadGrammar('source.nyx');
}

/** Tokeniza um texto: para cada linha, a lista de {inicio, fim, escopos}. */
function tokenizar(gramatica, texto) {
  let pilha = vsctm.INITIAL;
  const resultado = [];
  for (const linha of texto.split(/\r?\n/)) {
    const r = gramatica.tokenizeLine(linha, pilha);
    resultado.push(
      r.tokens.map((t) => ({ inicio: t.startIndex, fim: t.endIndex, escopos: t.scopes, texto: linha.slice(t.startIndex, t.endIndex) }))
    );
    pilha = r.ruleStack;
  }
  return resultado;
}

/** Escopos do caractere na posição `col` (começando em 0) da linha. */
function escoposEm(tokensLinha, col) {
  const t = tokensLinha.find((x) => x.inicio <= col && col < x.fim);
  return t ? t.escopos : [];
}

let falhas = 0;
let conferidos = 0;
function confere(cond, mensagem) {
  conferidos++;
  if (!cond) {
    falhas++;
    if (falhas <= 40) {
      console.log('FALHOU: ' + mensagem);
    }
  }
}

// ---------------------------------------------------------------------------
// 1. Casos à mão: [código, [[pedaço, escopo esperado, ocorrência (1 = primeira)], ...]]

const CASOS = [
  ['# um comentário', [['# um comentário', 'comment.line.number-sign.nyx'], ['#', 'punctuation.definition.comment.nyx']]],
  ['x = 3  # fim', [['# fim', 'comment.line.number-sign.nyx'], ['3', 'constant.numeric.integer.nyx']]],
  ['s = "a # não é comentário"', [['# não é comentário', 'string.quoted.double.nyx']]],
  ['s = "tab\\t, aspas \\" e barra \\\\ e \\0 e \\n"', [
    ['\\t', 'constant.character.escape.nyx'],
    ['\\"', 'constant.character.escape.nyx'],
    ['\\\\', 'constant.character.escape.nyx'],
    ['\\0', 'constant.character.escape.nyx'],
    ['\\n', 'constant.character.escape.nyx'],
  ]],
  ['s = "ruim \\q"', [['\\q', 'invalid.illegal.unknown-escape.nyx']]],
  ['n = 1_000_000', [['1_000_000', 'constant.numeric.integer.nyx']]],
  ['f = 3.14', [['3.14', 'constant.numeric.float.nyx']]],
  ['f = 1e9 + 2.5e-3 + 1_000.5E+10', [
    ['1e9', 'constant.numeric.float.nyx'],
    ['2.5e-3', 'constant.numeric.float.nyx'],
    ['1_000.5E+10', 'constant.numeric.float.nyx'],
  ]],
  ['x1 = y2', [['1', 'source.nyx'], ['2', 'source.nyx']]],
  ['print(f"olá {nome}, você tem {idade + 1} anos {{literal}}")', [
    ['f"', 'string.interpolated.nyx'],
    ['f', 'storage.type.string.nyx'],
    ['olá', 'string.interpolated.nyx'],
    ['{', 'punctuation.section.interpolation.begin.nyx'],
    ['nome', 'meta.embedded.expression.nyx'],
    ['1', 'constant.numeric.integer.nyx'],
    ['+', 'keyword.operator.arithmetic.nyx'],
    ['{{', 'constant.character.escape.nyx'],
    ['print', 'support.function.builtin.nyx'],
  ]],
  ['s = f"{len(l)} itens: {l[0]}"', [
    ['len', 'support.function.builtin.nyx'],
    ['0', 'constant.numeric.integer.nyx'],
    ['itens', 'string.interpolated.nyx'],
  ]],
  ['func soma(a: int, b: list[float]) -> dict[str, int]:', [
    ['func', 'storage.type.function.nyx'],
    ['soma', 'entity.name.function.nyx'],
    ['a', 'variable.parameter.nyx'],
    ['int', 'support.type.nyx'],
    ['b', 'variable.parameter.nyx'],
    ['list', 'support.type.nyx'],
    ['float', 'support.type.nyx'],
    ['->', 'punctuation.separator.annotation.result.nyx'],
    ['dict', 'support.type.nyx'],
    ['str', 'support.type.nyx'],
  ]],
  ['func maior(a, b):', [['maior', 'entity.name.function.nyx'], ['a', 'variable.parameter.nyx'], ['b', 'variable.parameter.nyx']]],
  ['func ação(nó: Nó) -> Nó:', [['ação', 'entity.name.function.nyx'], ['nó', 'variable.parameter.nyx'], ['Nó', 'entity.name.type.nyx']]],
  ['func maior(a: int, b: int) -> int { if a > b { return a } else { return b } }', [
    ['maior', 'entity.name.function.nyx'],
    ['if', 'keyword.control.nyx'],
    ['return', 'keyword.control.nyx'],
    ['else', 'keyword.control.nyx'],
  ]],
  ['struct Pessoa { nome: str; idade: int }', [
    ['struct', 'storage.type.struct.nyx'],
    ['Pessoa', 'entity.name.type.struct.nyx'],
    ['nome', 'variable.other.property.nyx'],
    ['str', 'support.type.nyx'],
    ['idade', 'variable.other.property.nyx'],
  ]],
  ['struct No:\n    valor: int\n    filhos: list[No]\n\nx = 1', [
    ['No', 'entity.name.type.struct.nyx'],
    ['valor', 'variable.other.property.nyx'],
    ['filhos', 'variable.other.property.nyx'],
    ['list', 'support.type.nyx'],
    ['No', 'entity.name.type.nyx', 2],
    ['x', 'source.nyx'],
  ]],
  ['enum Token:\n    Numero(valor: int)\n    Mais\nt = Token.Mais', [
    ['enum', 'storage.type.enum.nyx'],
    ['Token', 'entity.name.type.enum.nyx'],
    ['Numero', 'variable.other.enummember.nyx'],
    ['valor', 'variable.other.property.nyx'],
    ['Mais', 'variable.other.enummember.nyx'],
    ['Token', 'entity.name.type.enum.nyx', 2],
    ['Mais', 'variable.other.enummember.nyx', 2],
  ]],
  ['enum Cor { Vermelho; Rgb(r: int, g: int, b: int) }', [
    ['Cor', 'entity.name.type.enum.nyx'],
    ['Vermelho', 'variable.other.enummember.nyx'],
    ['Rgb', 'variable.other.enummember.nyx'],
    ['g', 'variable.other.property.nyx'],
  ]],
  ['match t:\n    case Token.Numero(v):\n        print(v)\n    case Token.Nome(_) | Token.Mais:\n        pass\n    case _:\n        pass', [
    ['match', 'keyword.control.nyx'],
    ['case', 'keyword.control.nyx'],
    ['Token', 'entity.name.type.enum.nyx'],
    ['Numero', 'variable.other.enummember.nyx'],
    ['v', 'variable.other.binding.nyx'],
    ['_', 'variable.language.wildcard.nyx'],
    ['|', 'keyword.operator.pattern.nyx'],
    ['Mais', 'variable.other.enummember.nyx'],
    ['pass', 'keyword.control.nyx'],
    ['_', 'variable.language.wildcard.nyx', 2],
  ]],
  ['    case "a" | "e":', [['"a"', 'string.quoted.double.nyx'], ['|', 'keyword.operator.pattern.nyx']]],
  ['import util.textos', [['import', 'keyword.control.import.nyx'], ['util.textos', 'entity.name.namespace.nyx']]],
  ['if a and not b or c in d:', [
    ['if', 'keyword.control.nyx'],
    ['and', 'keyword.operator.logical.nyx'],
    ['not', 'keyword.operator.logical.nyx'],
    ['or', 'keyword.operator.logical.nyx'],
    ['in', 'keyword.operator.logical.nyx'],
  ]],
  ['elif x: pass', [['elif', 'keyword.control.nyx']]],
  ['while true: break', [['while', 'keyword.control.nyx'], ['true', 'constant.language.boolean.nyx'], ['break', 'keyword.control.nyx']]],
  ['for i in range(10, 0, -2): continue', [
    ['for', 'keyword.control.nyx'],
    ['range', 'support.function.builtin.nyx'],
    ['continue', 'keyword.control.nyx'],
  ]],
  ['ok = false', [['false', 'constant.language.boolean.nyx']]],
  ['x = int(y) + float(z) + len(s) + ord(c) + byte(t, 0)', [
    ['int', 'support.function.builtin.nyx'],
    ['float', 'support.function.builtin.nyx'],
    ['len', 'support.function.builtin.nyx'],
    ['ord', 'support.function.builtin.nyx'],
    ['byte', 'support.function.builtin.nyx'],
  ]],
  ['y = sqrt(sin(a) * cos(b)) + floor(x) + abs(min(1, max(2, 3))) + random() + time()', [
    ['sqrt', 'support.function.builtin.nyx'],
    ['sin', 'support.function.builtin.nyx'],
    ['cos', 'support.function.builtin.nyx'],
    ['floor', 'support.function.builtin.nyx'],
    ['abs', 'support.function.builtin.nyx'],
    ['min', 'support.function.builtin.nyx'],
    ['max', 'support.function.builtin.nyx'],
    ['random', 'support.function.builtin.nyx'],
    ['time', 'support.function.builtin.nyx'],
  ]],
  ['time = 3', [['time', 'source.nyx']]],
  ['write_file("a.txt", read_file("b.txt")); exit(run("ls"))', [
    ['write_file', 'support.function.builtin.nyx'],
    ['read_file', 'support.function.builtin.nyx'],
    ['exit', 'support.function.builtin.nyx'],
    ['run', 'support.function.builtin.nyx'],
  ]],
  ['p = Ponto(1, 2); p.x = soma(p.y, 3)', [
    ['Ponto', 'entity.name.function.call.nyx'],
    ['x', 'variable.other.property.nyx'],
    ['soma', 'entity.name.function.call.nyx'],
  ]],
  ['l.append(4); d.get("a", 0)', [['append', 'entity.name.function.member.nyx'], ['get', 'entity.name.function.member.nyx']]],
  ['altura: float = 1.75', [['altura', 'variable.other.readwrite.nyx'], ['float', 'support.type.nyx'], ['1.75', 'constant.numeric.float.nyx']]],
  ['nomes: list[str] = []', [['list', 'support.type.nyx'], ['str', 'support.type.nyx']]],
  ['p: Ponto = Ponto(1, 2)', [['Ponto', 'entity.name.type.nyx']]],
  ['x = a // b + c /// d ** 2 % 3', [
    ['//', 'keyword.operator.arithmetic.nyx'],
    ['///', 'keyword.operator.arithmetic.nyx'],
    ['**', 'keyword.operator.arithmetic.nyx'],
    ['%', 'keyword.operator.arithmetic.nyx'],
  ]],
  ['x ///= 2; y //= 3; z **= 2; w <<= 1; v |= 4', [
    ['///=', 'keyword.operator.assignment.compound.nyx'],
    ['//=', 'keyword.operator.assignment.compound.nyx'],
    ['**=', 'keyword.operator.assignment.compound.nyx'],
    ['<<=', 'keyword.operator.assignment.compound.nyx'],
    ['|=', 'keyword.operator.assignment.compound.nyx'],
  ]],
  ['if a == b and c != d and e <= f: g = h << 2 & ~i ^ j | k >> 1', [
    ['==', 'keyword.operator.comparison.nyx'],
    ['!=', 'keyword.operator.comparison.nyx'],
    ['<=', 'keyword.operator.comparison.nyx'],
    ['<<', 'keyword.operator.bitwise.nyx'],
    ['&', 'keyword.operator.bitwise.nyx'],
    ['~', 'keyword.operator.bitwise.nyx'],
    ['^', 'keyword.operator.bitwise.nyx'],
    ['>>', 'keyword.operator.bitwise.nyx'],
  ]],
  ['s = "sem fim\nx = 1', [['sem fim', 'string.quoted.double.nyx'], ['x', 'source.nyx']]],
  ['ifx = elsewhere + format', [['ifx', 'source.nyx'], ['elsewhere', 'source.nyx'], ['format', 'source.nyx']]],
];

async function testarCasos(gramatica) {
  for (const [codigo, esperados] of CASOS) {
    const linhas = codigo.split('\n');
    const tokens = tokenizar(gramatica, codigo);
    for (const [pedaco, escopo, ocorrencia = 1] of esperados) {
      // acha a n-ésima ocorrência do pedaço no código (em qualquer linha)
      let achou = null;
      let n = 0;
      for (let l = 0; l < linhas.length && !achou; l++) {
        let de = 0;
        for (;;) {
          const i = linhas[l].indexOf(pedaco, de);
          if (i < 0) break;
          // só conta ocorrências que são palavras inteiras quando o pedaço é um nome
          const ehNome = /^[\p{L}_][\p{L}\p{N}_]*$/u.test(pedaco);
          const antes = linhas[l][i - 1] || ' ';
          const depois = linhas[l][i + pedaco.length] || ' ';
          if (!ehNome || (!/[\p{L}\p{N}_]/u.test(antes) && !/[\p{L}\p{N}_]/u.test(depois))) {
            n++;
            if (n === ocorrencia) {
              achou = [l, i];
              break;
            }
          }
          de = i + 1;
        }
      }
      if (!achou) {
        confere(false, `caso ${JSON.stringify(codigo)}: não achei ${JSON.stringify(pedaco)} #${ocorrencia}`);
        continue;
      }
      const [l, i] = achou;
      // todos os caracteres do pedaço precisam ter o escopo
      let ok = true;
      let visto = [];
      for (let c = i; c < i + pedaco.length; c++) {
        visto = escoposEm(tokens[l], c);
        if (escopo === 'source.nyx' ? visto.length !== 1 : !visto.includes(escopo)) {
          ok = false;
          break;
        }
      }
      confere(ok, `caso ${JSON.stringify(codigo)}: ${JSON.stringify(pedaco)} devia ter ${escopo}, tem ${visto.join(' ')}`);
    }
  }
}

// ---------------------------------------------------------------------------
// 2. Arquivos do repositório

const PALAVRAS_CONTROLE = new Set(['if', 'elif', 'else', 'while', 'for', 'break', 'continue', 'return', 'match', 'case', 'pass']);
const PALAVRAS_LOGICAS = new Set(['and', 'or', 'not', 'in']);
const ESCOPO_PALAVRA = {
  func: 'storage.type.function.nyx',
  struct: 'storage.type.struct.nyx',
  enum: 'storage.type.enum.nyx',
  import: 'keyword.control.import.nyx',
  true: 'constant.language.boolean.nyx',
  false: 'constant.language.boolean.nyx',
};

/**
 * Lexer de referência, só com o que a gramática precisa acertar: as mesmas
 * regras do lang/src/lexer.rs para comentários, textos, números e nomes.
 * Devolve [{linha, coluna, fim, tipo, texto}] com colunas em unidades UTF-16.
 */
function lexerReferencia(fonte) {
  const tokens = [];
  const linhas = fonte.split(/\r?\n/);
  linhas.forEach((linha, l) => {
    let i = 0;
    while (i < linha.length) {
      const c = linha[i];
      if (c === '#') {
        tokens.push({ linha: l, coluna: i, fim: linha.length, tipo: 'comentario' });
        break;
      }
      if (c === '"' || (c === 'f' && linha[i + 1] === '"' && !/[\p{L}\p{N}_]/u.test(linha[i - 1] || ' '))) {
        const inicio = i;
        i += c === 'f' ? 2 : 1;
        while (i < linha.length && linha[i] !== '"') {
          i += linha[i] === '\\' ? 2 : 1;
        }
        i++;
        tokens.push({ linha: l, coluna: inicio, fim: Math.min(i, linha.length), tipo: c === 'f' ? 'texto-f' : 'texto' });
        continue;
      }
      if (/[0-9]/.test(c)) {
        const m = /^\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d[\d_]*)?/.exec(linha.slice(i));
        const decimal = /[.eE]/.test(m[0]);
        tokens.push({ linha: l, coluna: i, fim: i + m[0].length, tipo: decimal ? 'decimal' : 'inteiro' });
        i += m[0].length;
        continue;
      }
      if (/[\p{L}_]/u.test(c) || c.charCodeAt(0) > 127) {
        const m = /^(?:[A-Za-z0-9_]|[^\x00-\x7F])+/.exec(linha.slice(i));
        const anterior = linha.slice(0, i).trimEnd();
        tokens.push({ linha: l, coluna: i, fim: i + m[0].length, tipo: 'nome', texto: m[0], depoisDePonto: anterior.endsWith('.') });
        i += m[0].length;
        continue;
      }
      i++;
    }
  });
  return tokens;
}

function testarArquivo(gramatica, arquivo) {
  const fonte = fs.readFileSync(arquivo, 'utf8');
  const tokens = tokenizar(gramatica, fonte);
  const relativo = path.relative(REPO, arquivo).replace(/\\/g, '/');
  // nenhum código válido tem partes "invalid"
  tokens.forEach((linha, l) => {
    for (const t of linha) {
      if (t.escopos.some((e) => e.startsWith('invalid'))) {
        confere(false, `${relativo}:${l + 1}:${t.inicio + 1}: ${JSON.stringify(t.texto)} marcado como ${t.escopos.join(' ')}`);
      }
    }
  });
  // o nome depois de func/struct/enum é destacado como definição
  fonte.split(/\r?\n/).forEach((texto, l) => {
    const m = /^(\s*)(func|struct|enum)\s+((?:[A-Za-z_]|[^\x00-\x7F])(?:[A-Za-z0-9_]|[^\x00-\x7F])*)/.exec(texto);
    if (!m) return;
    const col = texto.indexOf(m[3], m[1].length + m[2].length);
    const esperado = { func: 'entity.name.function.nyx', struct: 'entity.name.type.struct.nyx', enum: 'entity.name.type.enum.nyx' }[m[2]];
    const e = escoposEm(tokens[l], col);
    confere(e.includes(esperado), `${relativo}:${l + 1}: ${m[2]} ${m[3]} devia ter ${esperado}, tem ${e.join(' ')}`);
  });
  for (const ref of lexerReferencia(fonte)) {
    const linha = tokens[ref.linha];
    const onde = `${relativo}:${ref.linha + 1}:${ref.coluna + 1}`;
    const em = (col) => escoposEm(linha, col);
    const todos = (escopo) => {
      for (let c = ref.coluna; c < ref.fim; c++) {
        if (!em(c).some((e) => e.startsWith(escopo))) {
          return em(c);
        }
      }
      return null;
    };
    let errado = null;
    let esperado = null;
    if (ref.tipo === 'comentario') {
      esperado = 'comment.line.number-sign.nyx';
      errado = todos(esperado);
    } else if (ref.tipo === 'texto') {
      esperado = 'string.quoted.double.nyx';
      errado = todos(esperado);
    } else if (ref.tipo === 'texto-f') {
      esperado = 'string.interpolated.nyx';
      errado = todos(esperado);
    } else if (ref.tipo === 'inteiro' || ref.tipo === 'decimal') {
      esperado = ref.tipo === 'inteiro' ? 'constant.numeric.integer.nyx' : 'constant.numeric.float.nyx';
      errado = todos(esperado);
    } else if (ref.tipo === 'nome' && !ref.depoisDePonto) {
      if (PALAVRAS_CONTROLE.has(ref.texto)) {
        esperado = 'keyword.control.nyx';
      } else if (PALAVRAS_LOGICAS.has(ref.texto)) {
        esperado = 'keyword.operator.logical.nyx';
      } else if (ESCOPO_PALAVRA[ref.texto]) {
        esperado = ESCOPO_PALAVRA[ref.texto];
      } else {
        // um nome comum nunca pode virar palavra-chave
        const e = em(ref.coluna);
        const ehPalavra = e.some((x) => x.startsWith('keyword.') || x.startsWith('storage.type.') || x.startsWith('constant.language'));
        confere(!ehPalavra, `${onde}: o nome ${ref.texto} recebeu ${e.join(' ')}`);
        continue;
      }
      errado = todos(esperado);
    } else {
      continue;
    }
    confere(errado === null, `${onde}: ${ref.tipo} ${JSON.stringify(fonte.split(/\r?\n/)[ref.linha].slice(ref.coluna, ref.fim))} devia ter ${esperado}, tem ${(errado || []).join(' ')}`);
  }
}

function arquivosNyx() {
  const pastas = ['lang/tests/ok', 'lang/tests/ok/modulos', 'lang/bench', 'lang/examples', 'compilador', 'compilador/testes'];
  const lista = [];
  const visitar = (pasta) => {
    if (!fs.existsSync(pasta)) return;
    for (const e of fs.readdirSync(pasta, { withFileTypes: true })) {
      const p = path.join(pasta, e.name);
      if (e.isDirectory()) {
        visitar(p);
      } else if (e.name.endsWith('.nyx') && !e.name.startsWith('erro_')) {
        // os erro_*.nyx de compilador/testes têm erros de propósito
        lista.push(p);
      }
    }
  };
  for (const p of pastas) {
    visitar(path.join(REPO, p));
  }
  return [...new Set(lista)];
}

async function main() {
  const gramatica = await carregarGramatica();
  await testarCasos(gramatica);
  const casos = conferidos;
  const arquivos = arquivosNyx();
  for (const a of arquivos) {
    testarArquivo(gramatica, a);
  }
  console.log(`casos à mão: ${casos} conferências`);
  console.log(`arquivos do repositório: ${arquivos.length} arquivos, ${conferidos - casos} tokens conferidos`);
  if (falhas > 0) {
    console.log(`${falhas} falha(s)`);
    process.exit(1);
  }
  console.log('gramática: tudo certo');
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
