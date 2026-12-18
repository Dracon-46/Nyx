// Testa extension.js de ponta a ponta, sem abrir o VS Code: um "vscode"
// falso (só o que a extensão usa) registra os diagnósticos e o terminal, e o
// teste roda o compilador de verdade.
//
//   node testes/extensao.test.js
//
// Precisa do compilador em NYX ou em lang/target/release/. As partes que
// rodam o programa (Rodar e Compilar) precisam também do clang no PATH;
// sem ele, essas partes são puladas.

'use strict';

const assert = require('assert');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');

const REPO = path.resolve(__dirname, '..', '..', '..');
const NYX =
  process.env.NYX || path.join(REPO, 'lang', 'target', 'release', process.platform === 'win32' ? 'nyx.exe' : 'nyx');
if (!fs.existsSync(NYX)) {
  console.log('AVISO: compilador não encontrado; construa com cd lang && cargo build --release');
  process.exit(0);
}

// ---------------------------------------------------------------------------
// O vscode falso

const uris = new Map();
class Uri {
  constructor(scheme, fsPath) {
    this.scheme = scheme;
    this.fsPath = fsPath;
  }
  static file(p) {
    const u = new Uri('file', path.resolve(p));
    uris.set(u.toString(), u);
    return u;
  }
  static parse(s) {
    return uris.get(s) || new Uri(s.split(':')[0], s.replace(/^[a-z]+:\/*/, ''));
  }
  toString() {
    const p = process.platform === 'win32' ? this.fsPath.toLowerCase() : this.fsPath;
    return `${this.scheme}://${p.replace(/\\/g, '/')}`;
  }
}
class Position {
  constructor(line, character) {
    this.line = line;
    this.character = character;
  }
}
class Range {
  constructor(l1, c1, l2, c2) {
    this.start = new Position(l1, c1);
    this.end = new Position(l2, c2);
  }
}
class Diagnostic {
  constructor(range, message, severity) {
    this.range = range;
    this.message = message;
    this.severity = severity;
  }
}
class EventEmitter {
  constructor() {
    this.ouvintes = [];
    this.event = (f) => {
      this.ouvintes.push(f);
      return { dispose() {} };
    };
  }
  fire(x) {
    for (const f of this.ouvintes) f(x);
  }
}
const colecoes = {};
const ouvintes = {};
const comandos = {};
const textoTerminal = [];
const documentos = [];
const configuracao = { caminhoCompilador: NYX, 'diagnosticos.ativos': true, 'diagnosticos.aoDigitar': true, 'diagnosticos.esperaMs': 100 };
const ouvir = (nome) => (f) => {
  (ouvintes[nome] = ouvintes[nome] || []).push(f);
  return { dispose() {} };
};
const vscode = {
  Uri,
  Range,
  Position,
  Diagnostic,
  EventEmitter,
  DiagnosticSeverity: { Error: 0, Warning: 1 },
  ThemeIcon: class {},
  languages: {
    createDiagnosticCollection(nome) {
      const mapa = new Map();
      colecoes[nome] = mapa;
      return {
        set: (uri, lista) => mapa.set(uri.toString(), lista),
        delete: (uri) => mapa.delete(uri.toString()),
        dispose() {},
      };
    },
  },
  window: {
    activeTextEditor: null,
    createOutputChannel: () => ({ appendLine() {}, append() {}, dispose() {} }),
    showWarningMessage: (m) => {
      console.log('  (aviso da extensão: ' + m + ')');
      return Promise.resolve(undefined);
    },
    createTerminal(opcoes) {
      opcoes.pty.onDidWrite((t) => textoTerminal.push(t));
      setImmediate(() => opcoes.pty.open());
      return { show() {} };
    },
  },
  commands: {
    registerCommand: (nome, f) => {
      comandos[nome] = f;
      return { dispose() {} };
    },
    executeCommand() {},
  },
  workspace: {
    workspaceFolders: [],
    get textDocuments() {
      return documentos;
    },
    getConfiguration: () => ({ get: (k, padrao) => (k in configuracao ? configuracao[k] : padrao) }),
    onDidOpenTextDocument: ouvir('abrir'),
    onDidSaveTextDocument: ouvir('salvar'),
    onDidChangeTextDocument: ouvir('mudar'),
    onDidCloseTextDocument: ouvir('fechar'),
    onDidChangeConfiguration: ouvir('config'),
    openTextDocument: async (uri) => abrir(uri.fsPath),
  },
};

/** Documento falso: texto em memória, ligado (ou não) a um arquivo. */
function documento(uri, texto) {
  return {
    uri,
    languageId: 'nyx',
    texto,
    isDirty: false,
    get isUntitled() {
      return uri.scheme === 'untitled';
    },
    getText() {
      return this.texto;
    },
    get lineCount() {
      return this.texto.split(/\r?\n/).length;
    },
    lineAt(l) {
      return { text: this.texto.split(/\r?\n/)[l] };
    },
    async save() {
      fs.writeFileSync(uri.fsPath, this.texto);
      this.isDirty = false;
      return true;
    },
  };
}
function abrir(caminho) {
  const doc = documento(Uri.file(caminho), fs.readFileSync(caminho, 'utf8'));
  documentos.push(doc);
  for (const f of ouvintes.abrir || []) f(doc);
  return doc;
}
function fechar(doc) {
  documentos.splice(documentos.indexOf(doc), 1);
  for (const f of ouvintes.fechar || []) f(doc);
}

const carregarOriginal = Module._load;
Module._load = function (pedido, ...resto) {
  return pedido === 'vscode' ? vscode : carregarOriginal.call(this, pedido, ...resto);
};

// ---------------------------------------------------------------------------
// Os testes

const espera = (ms) => new Promise((r) => setTimeout(r, ms));
async function esperarAte(cond, mensagem, ms = 15000) {
  const fim = Date.now() + ms;
  while (Date.now() < fim) {
    if (cond()) return;
    await espera(30);
  }
  assert.fail('tempo esgotado: ' + mensagem);
}
const diagnosticos = (colecao, caminho) => colecoes[colecao].get(Uri.file(caminho).toString());
let conferidos = 0;

async function main() {
  const extensao = require('../extension');
  extensao.activate({ subscriptions: [] });
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'nyx-ext-teste-'));
  const err = path.join(REPO, 'lang', 'tests', 'err');

  // 1. arquivo salvo com erro: o diagnóstico aparece na palavra certa
  {
    const arq = path.join(err, 'campo_desconhecido.nyx'); // print(p.z) na linha 4, coluna 8
    const doc = abrir(arq);
    await esperarAte(() => diagnosticos('nyx', arq), 'diagnóstico de campo_desconhecido');
    const [d] = diagnosticos('nyx', arq);
    assert.strictEqual(diagnosticos('nyx', arq).length, 1);
    assert.deepStrictEqual([d.range.start.line, d.range.start.character, d.range.end.character], [3, 7, 8]);
    assert.strictEqual(d.message, "'P' não tem o campo 'z'");
    conferidos++;
    fechar(doc);
    assert.strictEqual(diagnosticos('nyx', arq).length, 0, 'fechar limpa');
    conferidos++;
  }

  // 2. erro dentro de um módulo importado: vai para o arquivo do módulo
  {
    const arq = path.join(err, 'erro_em_modulo.nyx');
    const modulo = path.join(err, 'modulos', 'com_erro.nyx');
    const doc = abrir(arq);
    await esperarAte(() => diagnosticos('nyx', modulo) && diagnosticos('nyx', modulo).length > 0, 'diagnóstico no módulo');
    const [d] = diagnosticos('nyx', modulo);
    assert.deepStrictEqual([d.range.start.line, d.range.start.character, d.range.end.character], [2, 4, 10]); // "return"
    assert.ok(!diagnosticos('nyx', arq) || diagnosticos('nyx', arq).length === 0);
    conferidos++;
    fechar(doc);
  }

  // 3. digitando: confere uma cópia temporária, com acentos na linha
  {
    const arq = path.join(tmp, 'digita.nyx');
    fs.writeFileSync(arq, 'x = 1\nprint(x)\n');
    const doc = abrir(arq);
    await espera(1500);
    assert.strictEqual((diagnosticos('nyx', arq) || []).length, 0, 'arquivo certo sem erros');
    doc.texto = 'ação = 1\nprint("é", ação + nada)\n';
    doc.isDirty = true;
    for (const f of ouvintes.mudar) f({ document: doc, contentChanges: [{}] });
    await esperarAte(() => (diagnosticos('nyx', arq) || []).length > 0, 'diagnóstico ao digitar');
    const [d] = diagnosticos('nyx', arq);
    assert.match(d.message, /nada/);
    // "nada" começa na coluna 19 (caracteres) = posição 18 no VS Code
    assert.deepStrictEqual([d.range.start.line, d.range.start.character, d.range.end.character], [1, 18, 22]);
    const sobras = fs.readdirSync(path.join(os.tmpdir(), 'nyx-vscode')).filter((n) => n.includes(`-${process.pid}-`));
    assert.deepStrictEqual(sobras, [], 'a cópia temporária foi apagada');
    conferidos++;
    // corrigiu e salvou: o erro some
    doc.texto = 'ação = 1\nprint("é", ação)\n';
    await doc.save();
    for (const f of ouvintes.salvar) f(doc);
    await esperarAte(() => diagnosticos('nyx', arq).length === 0, 'erro some ao salvar');
    conferidos++;
    fechar(doc);
  }

  // 4. digitando num arquivo que importa outro: a cópia fica ao lado (os imports funcionam)
  {
    fs.mkdirSync(path.join(tmp, 'util'));
    fs.writeFileSync(path.join(tmp, 'util', 'conta.nyx'), 'func dobro(x: int) -> int:\n    return x * 2\n');
    const arq = path.join(tmp, 'principal.nyx');
    fs.writeFileSync(arq, 'import util.conta\nprint(dobro(2))\n');
    const doc = abrir(arq);
    await espera(1500);
    assert.strictEqual((diagnosticos('nyx', arq) || []).length, 0, 'import resolvido');
    doc.texto = 'import util.conta\nprint(dobro("a"))\n';
    doc.isDirty = true;
    for (const f of ouvintes.mudar) f({ document: doc, contentChanges: [{}] });
    await esperarAte(() => (diagnosticos('nyx', arq) || []).length + (diagnosticos('nyx', path.join(tmp, 'util', 'conta.nyx')) || []).length > 0, 'erro com import');
    await espera(300);
    const sobras = fs.readdirSync(tmp).filter((n) => n.startsWith('.nyx-rascunho'));
    assert.deepStrictEqual(sobras, [], 'a cópia ao lado foi apagada');
    conferidos++;
    fechar(doc);
  }

  // 5. Rodar e Compilar (precisam do clang)
  const temClang = cp.spawnSync('clang', ['--version']).status === 0;
  if (!temClang) {
    console.log('AVISO: clang não está no PATH; pulei Rodar e Compilar');
  } else {
    // programa que para com erro: a linha fica marcada
    const arq = path.join(tmp, 'divide.nyx');
    fs.writeFileSync(arq, 'print("antes")\nzero = 0\nprint(10 / zero)\n');
    const doc = abrir(arq);
    vscode.window.activeTextEditor = { document: doc };
    textoTerminal.length = 0;
    await comandos['nyx.rodar']();
    await esperarAte(() => (diagnosticos('nyx-execucao', arq) || []).length > 0, 'erro de execução');
    const [d] = diagnosticos('nyx-execucao', arq);
    assert.deepStrictEqual([d.range.start.line, d.range.start.character, d.range.end.character], [2, 0, 16]);
    assert.match(d.message, /divisão por zero/);
    const terminal = textoTerminal.join('');
    assert.match(terminal, /antes\r\n/);
    assert.match(terminal, /terminou com código 1/);
    conferidos++;
    // editar o arquivo apaga o erro de execução
    for (const f of ouvintes.mudar) f({ document: doc, contentChanges: [{}] });
    assert.ok(!diagnosticos('nyx-execucao', arq), 'editar limpa o erro de execução');
    conferidos++;

    // erro de execução dentro de um módulo
    const pastaFalha = path.join(REPO, 'lang', 'tests', 'falha');
    const docModulo = abrir(path.join(pastaFalha, 'erro_em_modulo.nyx'));
    vscode.window.activeTextEditor = { document: docModulo };
    await comandos['nyx.rodar']();
    const lista = path.join(pastaFalha, 'modulos', 'lista.nyx');
    await esperarAte(() => (diagnosticos('nyx-execucao', lista) || []).length > 0, 'erro de execução no módulo');
    assert.strictEqual(diagnosticos('nyx-execucao', lista)[0].range.start.line, 2);
    conferidos++;
    fechar(docModulo);

    // compilar: gera o executável ao lado
    doc.texto = 'print("oi")\n';
    doc.isDirty = true;
    vscode.window.activeTextEditor = { document: doc };
    textoTerminal.length = 0;
    await comandos['nyx.compilar']();
    const exe = path.join(tmp, process.platform === 'win32' ? 'divide.exe' : 'divide');
    await esperarAte(() => textoTerminal.join('').includes('executável gerado'), 'compilar');
    assert.ok(fs.existsSync(exe), 'executável existe');
    assert.strictEqual(cp.spawnSync(exe, { encoding: 'utf8' }).stdout.trim(), 'oi', 'executável roda');
    assert.strictEqual(fs.readFileSync(arq, 'utf8'), 'print("oi")\n', 'salvou antes de compilar');
    conferidos++;

    // erro de compilação ao rodar: vira diagnóstico também
    doc.texto = 'print(y)\n';
    doc.isDirty = true;
    await comandos['nyx.rodar']();
    await esperarAte(() => (diagnosticos('nyx', arq) || []).some((x) => /'y'/.test(x.message)), 'erro de compilação ao rodar');
    conferidos++;
    fechar(doc);
  }

  // 6. compilador que não existe: avisa e não quebra
  {
    configuracao.caminhoCompilador = path.join(tmp, 'nao-existe-nyx');
    for (const f of ouvintes.config) f({ affectsConfiguration: () => true });
    const arq = path.join(tmp, 'qualquer.nyx');
    fs.writeFileSync(arq, 'print(1)\n');
    const doc = abrir(arq);
    await espera(800);
    assert.strictEqual((diagnosticos('nyx', arq) || []).length, 0);
    conferidos++;
    fechar(doc);
  }

  extensao.deactivate();
  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(`extensão: tudo certo (${conferidos} cenários)`);
  process.exit(0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
