// Extensão da Nyx para o VS Code.
//
// O que ela faz:
// - confere o arquivo com `nyx ir` ao abrir, ao salvar e (depois de uma
//   pausa) enquanto você digita, e mostra os erros no lugar certo do código;
// - "Nyx: Rodar arquivo" e "Nyx: Compilar arquivo" rodam o compilador num
//   terminal próprio; se o programa parar com um erro ("erro na linha 3:
//   ..."), a linha do erro também fica marcada no editor.
//
// JavaScript puro, sem passo de build: o VS Code carrega este arquivo direto.
// A leitura das mensagens do compilador fica em analise.js (testável sem o
// VS Code).

'use strict';

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { StringDecoder } = require('string_decoder');
const analise = require('./analise');

/** Erros de compilação (de `nyx ir`, `nyx build` e `nyx run`). */
let colecaoCompilacao;
/** Erros que aconteceram enquanto o programa rodava. */
let colecaoExecucao;
/** Canal "Nyx" no painel Saída, com o que a extensão rodou. */
let saida;

/** Conferências esperando a pausa na digitação: uri -> temporizador. */
const esperando = new Map();
/** Conferências rodando: uri -> processo do compilador. */
const rodando = new Map();
/** Número da última conferência de cada arquivo, para jogar fora respostas velhas. */
const geracao = new Map();
/**
 * Erros de compilação por origem. A origem é o arquivo conferido; os erros
 * podem estar nele ou num arquivo que ele importa. origem -> (uri -> erros).
 */
const porOrigem = new Map();
/** Só avisa uma vez que o compilador não foi encontrado. */
let jaAvisouSemCompilador = false;
/** O terminal "Nyx" (criado no primeiro uso). */
let terminalNyx = null;

/** Tempo máximo de uma conferência, para um compilador travado não acumular processos. */
const TEMPO_MAXIMO_MS = 20000;

// ---------------------------------------------------------------------------
// Ativação

function activate(context) {
  colecaoCompilacao = vscode.languages.createDiagnosticCollection('nyx');
  colecaoExecucao = vscode.languages.createDiagnosticCollection('nyx-execucao');
  saida = vscode.window.createOutputChannel('Nyx');

  context.subscriptions.push(
    colecaoCompilacao,
    colecaoExecucao,
    saida,
    vscode.commands.registerCommand('nyx.rodar', (uri) => rodarCompilador('run', uri)),
    vscode.commands.registerCommand('nyx.compilar', (uri) => rodarCompilador('build', uri)),
    vscode.commands.registerCommand('nyx.conferir', () => {
      const editor = vscode.window.activeTextEditor;
      if (editor && ehNyx(editor.document)) {
        conferir(editor.document);
      }
    }),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (ehNyx(doc)) {
        conferir(doc);
      }
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (ehNyx(doc)) {
        conferir(doc);
      }
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (!ehNyx(ev.document) || ev.contentChanges.length === 0) {
        return;
      }
      // o código mudou: o erro da última execução pode não valer mais
      colecaoExecucao.delete(ev.document.uri);
      if (config().get('diagnosticos.aoDigitar', true)) {
        agendarConferencia(ev.document);
      }
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      const chave = doc.uri.toString();
      cancelarConferencia(chave);
      publicar(chave, new Map());
      colecaoExecucao.delete(doc.uri);
    }),
    vscode.workspace.onDidChangeConfiguration((ev) => {
      if (ev.affectsConfiguration('nyx')) {
        jaAvisouSemCompilador = false;
        conferirTodos();
      }
    }),
    { dispose: encerrarTudo }
  );

  conferirTodos();
}

function deactivate() {
  encerrarTudo();
}

/** Para os temporizadores, as conferências e o programa no terminal. */
function encerrarTudo() {
  for (const chave of [...esperando.keys(), ...rodando.keys()]) {
    cancelarConferencia(chave);
  }
  if (terminalNyx) {
    terminalNyx.parar();
  }
}

// ---------------------------------------------------------------------------
// Configuração

function config() {
  return vscode.workspace.getConfiguration('nyx');
}

/** Caminho do compilador, com ~ e ${workspaceFolder} trocados. */
function caminhoCompilador() {
  let c = String(config().get('caminhoCompilador') || 'nyx').trim() || 'nyx';
  c = c.replace(/^~(?=$|[\\/])/, os.homedir());
  if (c.includes('${workspaceFolder}')) {
    const pastas = vscode.workspace.workspaceFolders;
    const raiz = pastas && pastas.length > 0 ? pastas[0].uri.fsPath : '';
    c = c.split('${workspaceFolder}').join(raiz);
  }
  return c;
}

/** Só arquivos .nyx de verdade (no disco ou ainda sem nome), não as cópias do git. */
function ehNyx(doc) {
  return doc.languageId === 'nyx' && (doc.uri.scheme === 'file' || doc.uri.scheme === 'untitled');
}

/** O compilador não foi encontrado: avisa uma vez, com um botão para a configuração. */
function avisarSemCompilador(erro) {
  saida.appendLine(`não consegui rodar o compilador "${caminhoCompilador()}": ${erro.message}`);
  if (jaAvisouSemCompilador) {
    return;
  }
  jaAvisouSemCompilador = true;
  const botao = 'Abrir configuração';
  vscode.window
    .showWarningMessage(
      `Nyx: não encontrei o compilador "${caminhoCompilador()}". ` +
        'Coloque o nyx no PATH ou escreva o caminho em "nyx.caminhoCompilador".',
      botao
    )
    .then((escolha) => {
      if (escolha === botao) {
        vscode.commands.executeCommand('workbench.action.openSettings', 'nyx.caminhoCompilador');
      }
    });
}

// ---------------------------------------------------------------------------
// Conferência (diagnósticos)

function conferirTodos() {
  for (const doc of vscode.workspace.textDocuments) {
    if (ehNyx(doc)) {
      conferir(doc);
    }
  }
}

/** Espera a pausa na digitação antes de conferir. */
function agendarConferencia(doc) {
  const chave = doc.uri.toString();
  const anterior = esperando.get(chave);
  if (anterior) {
    clearTimeout(anterior);
  }
  const espera = Math.max(100, Number(config().get('diagnosticos.esperaMs', 600)) || 600);
  esperando.set(
    chave,
    setTimeout(() => {
      esperando.delete(chave);
      conferir(doc);
    }, espera)
  );
}

/** Desiste da conferência agendada ou em andamento de um arquivo. */
function cancelarConferencia(chave) {
  const t = esperando.get(chave);
  if (t) {
    clearTimeout(t);
    esperando.delete(chave);
  }
  const p = rodando.get(chave);
  if (p) {
    rodando.delete(chave);
    matar(p);
  }
  geracao.set(chave, (geracao.get(chave) || 0) + 1);
}

/**
 * Roda `nyx ir` no arquivo e mostra os erros. Se o arquivo no disco está
 * igual ao do editor, compila o próprio arquivo; senão (alterações não
 * salvas, ou arquivo sem nome), compila uma cópia temporária do texto do
 * editor.
 */
function conferir(doc) {
  const chave = doc.uri.toString();
  cancelarConferencia(chave);
  if (!config().get('diagnosticos.ativos', true)) {
    publicar(chave, new Map());
    return;
  }
  const minhaGeracao = geracao.get(chave);

  // O que compilar: o arquivo salvo ou uma cópia do texto do editor.
  let pasta;
  let nome;
  let temporario = null;
  if (doc.uri.scheme === 'file' && !doc.isDirty) {
    pasta = path.dirname(doc.uri.fsPath);
    nome = path.basename(doc.uri.fsPath);
  } else {
    const texto = doc.getText();
    const base = doc.uri.scheme === 'file' ? path.basename(doc.uri.fsPath) : 'sem-titulo.nyx';
    // Os imports partem da pasta do arquivo principal: se o arquivo importa
    // outros, a cópia precisa ficar ao lado dele. Senão, vai para a pasta
    // temporária do sistema e não aparece no seu projeto.
    if (doc.uri.scheme === 'file' && analise.importsDe(texto).length > 0) {
      pasta = path.dirname(doc.uri.fsPath);
    } else {
      pasta = path.join(os.tmpdir(), 'nyx-vscode');
    }
    nome = `.nyx-rascunho-${process.pid}-${minhaGeracao}-${base}`;
    temporario = path.join(pasta, nome);
    try {
      fs.mkdirSync(pasta, { recursive: true });
      fs.writeFileSync(temporario, texto, 'utf8');
    } catch (e) {
      saida.appendLine(`não consegui criar a cópia temporária ${temporario}: ${e.message}`);
      return;
    }
  }
  const apagarTemporario = () => {
    if (temporario) {
      fs.unlink(temporario, () => {});
      temporario = null;
    }
  };

  let processo;
  try {
    // A saída normal (o código LLVM) não interessa: só os erros.
    processo = cp.spawn(caminhoCompilador(), ['ir', nome], {
      cwd: pasta,
      stdio: ['ignore', 'ignore', 'pipe'],
      windowsHide: true,
    });
  } catch (e) {
    apagarTemporario();
    avisarSemCompilador(e);
    return;
  }
  rodando.set(chave, processo);

  const pedacos = [];
  processo.stderr.on('data', (d) => pedacos.push(d));
  const relogio = setTimeout(() => {
    saida.appendLine(`a conferência de ${nome} demorou mais de ${TEMPO_MAXIMO_MS / 1000} s e foi cancelada`);
    matar(processo);
  }, TEMPO_MAXIMO_MS);

  processo.on('error', (e) => {
    clearTimeout(relogio);
    if (rodando.get(chave) === processo) {
      rodando.delete(chave);
    }
    apagarTemporario();
    avisarSemCompilador(e);
  });

  processo.on('close', (codigo) => {
    clearTimeout(relogio);
    if (rodando.get(chave) === processo) {
      rodando.delete(chave);
    }
    const caminhoTemporario = temporario;
    apagarTemporario();
    if (geracao.get(chave) !== minhaGeracao || codigo === null) {
      return; // uma conferência mais nova já começou, ou esta foi cancelada
    }
    const textoErro = Buffer.concat(pedacos).toString('utf8');
    const erros = analise.lerErrosCompilacao(textoErro, pasta);
    if (codigo !== 0 && erros.length === 0 && textoErro.trim() !== '') {
      // falhou sem dizer onde: mostra a primeira linha no começo do arquivo
      erros.push({
        arquivo: null,
        linha: 1,
        coluna: 1,
        mensagem: textoErro.trim().split(/\r?\n/)[0],
        trecho: null,
      });
    }
    if (erros.length > 0) {
      saida.appendLine(`nyx ir ${doc.uri.scheme === 'file' ? doc.uri.fsPath : nome}:`);
      saida.append(textoErro.endsWith('\n') ? textoErro : textoErro + '\n');
    }
    const proprio = caminhoTemporario || (doc.uri.scheme === 'file' ? doc.uri.fsPath : null);
    publicar(chave, diagnosticosDeCompilacao(erros, doc, proprio));
  });
}

/**
 * Transforma os erros lidos da saída do compilador em diagnósticos,
 * agrupados pelo arquivo em que cada erro está.
 *
 * @param erros saída de analise.lerErrosCompilacao
 * @param doc documento que foi compilado
 * @param proprio caminho que o compilador usou para esse documento (o
 *   arquivo dele ou a cópia temporária)
 * @returns {Map<string, vscode.Diagnostic[]>} uri -> diagnósticos
 */
function diagnosticosDeCompilacao(erros, doc, proprio) {
  const mapa = new Map();
  for (const e of erros) {
    let uri;
    let docDoErro = null;
    if (e.arquivo === null || (proprio && mesmoCaminho(e.arquivo, proprio))) {
      uri = doc.uri;
      docDoErro = doc;
    } else {
      uri = vscode.Uri.file(e.arquivo);
      docDoErro = vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString()) || null;
    }
    const faixa = faixaDoErro(docDoErro, e.linha, e.coluna, e.trecho);
    const d = new vscode.Diagnostic(faixa, e.mensagem, vscode.DiagnosticSeverity.Error);
    d.source = 'nyx';
    const chave = uri.toString();
    if (!mapa.has(chave)) {
      mapa.set(chave, []);
    }
    mapa.get(chave).push(d);
  }
  return mapa;
}

/**
 * A faixa a sublinhar: da coluna do erro até o fim da palavra (nome ou
 * número) que começa ali, ou um caractere só.
 */
function faixaDoErro(doc, linha, coluna, trecho) {
  let l = Math.max(0, linha - 1);
  let texto = trecho;
  if (doc) {
    l = Math.min(l, Math.max(0, doc.lineCount - 1));
    texto = doc.lineAt(l).text;
  }
  if (texto === null || texto === undefined) {
    const c = Math.max(0, coluna - 1);
    return new vscode.Range(l, c, l, c + 1);
  }
  let inicio = analise.colunaParaUtf16(texto, coluna);
  if (inicio >= texto.length) {
    // erro no fim da linha (por exemplo, faltou algo): marca o último caractere
    inicio = Math.max(0, texto.length - 1);
    return new vscode.Range(l, inicio, l, texto.length);
  }
  const palavra = /^(?:[A-Za-z0-9_]|[^\x00-\x7F\s])+/.exec(texto.slice(inicio));
  const fim = inicio + (palavra ? palavra[0].length : 1);
  return new vscode.Range(l, inicio, l, fim);
}

function mesmoCaminho(a, b) {
  const na = path.resolve(a);
  const nb = path.resolve(b);
  return process.platform === 'win32' ? na.toLowerCase() === nb.toLowerCase() : na === nb;
}

/**
 * Troca os erros de uma origem e atualiza todos os arquivos afetados (os da
 * conferência anterior e os da nova). Um arquivo pode receber erros de mais
 * de uma origem (ele mesmo e quem o importa); os repetidos aparecem uma vez.
 */
function publicar(origem, mapa) {
  const anterior = porOrigem.get(origem) || new Map();
  if (mapa.size === 0) {
    porOrigem.delete(origem);
  } else {
    porOrigem.set(origem, mapa);
  }
  const afetados = new Set([...anterior.keys(), ...mapa.keys(), origem]);
  for (const chave of afetados) {
    const juntos = [];
    const vistos = new Set();
    for (const m of porOrigem.values()) {
      for (const d of m.get(chave) || []) {
        const id = `${d.range.start.line}:${d.range.start.character}:${d.message}`;
        if (!vistos.has(id)) {
          vistos.add(id);
          juntos.push(d);
        }
      }
    }
    colecaoCompilacao.set(vscode.Uri.parse(chave), juntos);
  }
}

// ---------------------------------------------------------------------------
// Rodar e compilar

/**
 * "Nyx: Rodar arquivo" (acao = 'run') e "Nyx: Compilar arquivo"
 * (acao = 'build'). `uri` vem quando o comando é chamado pelo botão no
 * título do editor.
 */
async function rodarCompilador(acao, uri) {
  let doc = null;
  if (uri instanceof vscode.Uri) {
    doc = vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString()) || null;
    if (!doc) {
      doc = await vscode.workspace.openTextDocument(uri);
    }
  } else if (vscode.window.activeTextEditor) {
    doc = vscode.window.activeTextEditor.document;
  }
  if (!doc || doc.languageId !== 'nyx') {
    vscode.window.showWarningMessage('Nyx: abra um arquivo .nyx primeiro.');
    return;
  }
  if (doc.isUntitled || doc.uri.scheme !== 'file') {
    vscode.window.showWarningMessage('Nyx: salve o arquivo (com a extensão .nyx) antes de rodar ou compilar.');
    return;
  }
  if (doc.isDirty && config().get('salvarAntesDeRodar', true)) {
    const salvou = await doc.save();
    if (!salvou) {
      vscode.window.showWarningMessage('Nyx: não consegui salvar o arquivo.');
      return;
    }
  }

  const arquivo = doc.uri.fsPath;
  const pasta = path.dirname(arquivo);
  const args = acao === 'run' ? ['run', arquivo] : ['build', arquivo, '-o', analise.nomeExecutavel(arquivo)];
  colecaoExecucao.delete(doc.uri);

  if (!terminalNyx) {
    terminalNyx = new TerminalNyx();
  }
  terminalNyx.executar(caminhoCompilador(), args, pasta, (codigo, textoErro) => {
    // Erros de compilação: marcam o código como os da conferência.
    const errosCompilacao = analise.lerErrosCompilacao(textoErro, pasta).filter((e) => e.arquivo !== null);
    if (errosCompilacao.length > 0) {
      publicar(doc.uri.toString(), diagnosticosDeCompilacao(errosCompilacao, doc, arquivo));
    }
    // Erros enquanto o programa rodava: marcam a linha onde ele parou.
    if (acao === 'run' && codigo !== 0) {
      mostrarErrosExecucao(arquivo, textoErro);
    }
    if (acao === 'build' && codigo === 0) {
      saida.appendLine(`executável gerado: ${analise.nomeExecutavel(arquivo)}`);
    }
  });
}

/** Marca no editor a linha em que o programa parou ("erro na linha N: ..."). */
function mostrarErrosExecucao(principal, textoErro) {
  const erros = analise.lerErrosExecucao(textoErro);
  if (erros.length === 0) {
    return;
  }
  const ler = (caminho) => {
    const aberto = vscode.workspace.textDocuments.find((d) => d.uri.scheme === 'file' && mesmoCaminho(d.uri.fsPath, caminho));
    if (aberto) {
      return aberto.getText();
    }
    try {
      return fs.readFileSync(caminho, 'utf8');
    } catch (e) {
      return null;
    }
  };
  let arquivos = null; // só procura os imports se precisar
  const mapa = new Map();
  for (const e of erros) {
    let caminho = principal;
    if (e.arquivo !== null && e.arquivo !== path.basename(principal)) {
      arquivos = arquivos || analise.arquivosDoPrograma(principal, ler);
      caminho = arquivos.find((a) => path.basename(a) === e.arquivo);
      if (!caminho) {
        continue; // não achei o arquivo: o erro fica só no terminal
      }
    }
    const texto = ler(caminho) || '';
    const linhas = texto.split(/\r?\n/);
    const l = Math.min(Math.max(0, e.linha - 1), Math.max(0, linhas.length - 1));
    const textoLinha = linhas[l] || '';
    const inicio = textoLinha.length - textoLinha.trimStart().length;
    const faixa = new vscode.Range(l, inicio, l, Math.max(inicio + 1, textoLinha.trimEnd().length));
    const d = new vscode.Diagnostic(faixa, `o programa parou aqui: ${e.mensagem}`, vscode.DiagnosticSeverity.Error);
    d.source = 'nyx (execução)';
    const uri = vscode.Uri.file(caminho);
    const chave = uri.toString();
    if (!mapa.has(chave)) {
      mapa.set(chave, { uri, lista: [] });
    }
    mapa.get(chave).lista.push(d);
  }
  for (const { uri, lista } of mapa.values()) {
    colecaoExecucao.set(uri, lista);
  }
}

/** Mata um processo e os que ele criou (no Windows, o programa que o `nyx run` abriu). */
function matar(processo) {
  if (!processo || processo.exitCode !== null || processo.signalCode !== null) {
    return;
  }
  if (process.platform === 'win32' && processo.pid) {
    cp.execFile('taskkill', ['/pid', String(processo.pid), '/T', '/F'], { windowsHide: true }, () => {});
  } else {
    processo.kill();
  }
}

/**
 * Terminal "Nyx": um pseudoterminal do VS Code. A extensão roda o
 * compilador sem passar por um shell (nada de aspas diferentes no
 * PowerShell, no cmd e no bash), mostra a saída no terminal e fica com o
 * texto dos erros para marcar o código.
 */
class TerminalNyx {
  constructor() {
    this.emissorEscrita = new vscode.EventEmitter();
    this.emissorFechar = new vscode.EventEmitter();
    this.aberto = false;
    this.fila = []; // o que foi escrito antes do terminal abrir
    this.processo = null;
    this.digitado = ''; // linha que a pessoa está digitando para o programa
    const pty = {
      onDidWrite: this.emissorEscrita.event,
      onDidClose: this.emissorFechar.event,
      open: () => {
        this.aberto = true;
        for (const t of this.fila) {
          this.emissorEscrita.fire(t);
        }
        this.fila = [];
      },
      close: () => {
        // a pessoa fechou o terminal: para o programa e esquece o terminal
        this.aberto = false;
        this.parar();
        if (terminalNyx === this) {
          terminalNyx = null;
        }
      },
      handleInput: (dados) => this.entrada(dados),
    };
    this.terminal = vscode.window.createTerminal({
      name: 'Nyx',
      pty,
      iconPath: new vscode.ThemeIcon('play'),
    });
  }

  /** Escreve no terminal (que quer \r\n no fim das linhas). */
  escrever(texto) {
    const t = texto.replace(/\r?\n/g, '\r\n');
    if (this.aberto) {
      this.emissorEscrita.fire(t);
    } else {
      this.fila.push(t);
    }
  }

  /** Para o programa que está rodando, se houver. */
  parar() {
    if (this.processo) {
      const p = this.processo;
      this.processo = null;
      p.parado = true;
      matar(p);
    }
  }

  /**
   * Roda o compilador e mostra a saída. Ao terminar, chama
   * aoTerminar(código de saída ou null, texto do stderr).
   */
  executar(compilador, args, pasta, aoTerminar) {
    this.parar();
    this.digitado = '';
    this.terminal.show(true);
    const mostrado = ['nyx', args[0], ...args.slice(1).map((a) => (path.isAbsolute(a) ? path.relative(pasta, a) || a : a))]
      .map((a) => (/\s/.test(a) ? `"${a}"` : a))
      .join(' ');
    this.escrever(`\x1b[90m> ${mostrado}\x1b[0m\n`);
    saida.appendLine(`${compilador} ${args.join(' ')}   (pasta: ${pasta})`);

    let processo;
    try {
      processo = cp.spawn(compilador, args, { cwd: pasta, windowsHide: true });
    } catch (e) {
      this.escrever(`\x1b[31mnão consegui rodar o compilador "${compilador}": ${e.message}\x1b[0m\n`);
      avisarSemCompilador(e);
      return;
    }
    this.processo = processo;
    const decOut = new StringDecoder('utf8');
    const decErr = new StringDecoder('utf8');
    let textoErro = '';
    let falhou = false;

    processo.stdout.on('data', (d) => this.escrever(decOut.write(d)));
    processo.stderr.on('data', (d) => {
      const t = decErr.write(d);
      if (textoErro.length < 1 << 20) {
        textoErro += t;
      }
      this.escrever(`\x1b[31m${t}\x1b[0m`);
    });
    processo.stdin.on('error', () => {}); // o programa pode fechar a entrada antes de nós

    processo.on('error', (e) => {
      falhou = true;
      if (this.processo === processo) {
        this.processo = null;
      }
      this.escrever(`\x1b[31mnão consegui rodar o compilador "${compilador}": ${e.message}\x1b[0m\n`);
      this.escrever('\x1b[90m(confira a configuração "nyx.caminhoCompilador")\x1b[0m\n');
      avisarSemCompilador(e);
    });

    processo.on('close', (codigo) => {
      if (falhou) {
        return;
      }
      this.escrever(decOut.end());
      const resto = decErr.end();
      textoErro += resto;
      this.escrever(resto ? `\x1b[31m${resto}\x1b[0m` : '');
      if (this.processo === processo) {
        this.processo = null;
      }
      if (processo.parado) {
        this.escrever('\n\x1b[90m[parado]\x1b[0m\n\n');
        return;
      }
      const cor = codigo === 0 ? '32' : '31';
      const fim = args[0] === 'build' && codigo === 0 ? `executável gerado: ${path.basename(args[3])}` : `terminou com código ${codigo}`;
      this.escrever(`\n\x1b[${cor}m[${fim}]\x1b[0m\n\n`);
      aoTerminar(codigo, textoErro);
    });
  }

  /**
   * O que a pessoa digita no terminal vai para a entrada do programa,
   * uma linha por vez (Enter manda a linha; Backspace apaga; Ctrl+C para o
   * programa; Ctrl+D fecha a entrada).
   */
  entrada(dados) {
    const p = this.processo;
    if (!p) {
      return;
    }
    if (dados.startsWith('\x1b')) {
      return; // setas e outras teclas especiais: ignoradas
    }
    for (const c of dados) {
      if (c === '\x03') {
        this.escrever('^C');
        this.parar();
        return;
      } else if (c === '\x04') {
        p.stdin.end();
      } else if (c === '\r' || c === '\n') {
        p.stdin.write(this.digitado + '\n');
        this.digitado = '';
        this.escrever('\n');
      } else if (c === '\x7f' || c === '\b') {
        if (this.digitado.length > 0) {
          this.digitado = [...this.digitado].slice(0, -1).join('');
          this.escrever('\b \b');
        }
      } else if (c >= ' ') {
        this.digitado += c;
        this.escrever(c);
      }
    }
  }
}

module.exports = { activate, deactivate };
