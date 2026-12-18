// Testa analise.js (a leitura das mensagens do compilador) com saídas reais.
//
//   node testes/analise.test.js
//
// - Erros de compilação: roda `nyx ir` em cada arquivo de lang/tests/err/ do
//   jeito que a extensão roda (na pasta do arquivo) e confere que cada erro
//   aponta um arquivo que existe, numa linha que existe, e que o trecho que
//   o compilador mostrou é mesmo aquela linha do arquivo.
//   O compilador é procurado em NYX, depois em lang/target/release/.
// - Erros de execução: lê os .erro de lang/tests/falha/ (a saída esperada de
//   cada programa que para com erro) e confere a linha que eles apontam.
// - Casos à mão: caminhos do Windows, colunas com acentos e emojis, imports.

'use strict';

const assert = require('assert');
const cp = require('child_process');
const fs = require('fs');
const path = require('path');
const analise = require('../analise');

const REPO = path.resolve(__dirname, '..', '..', '..');
let conferidos = 0;
function ok(cond, mensagem) {
  conferidos++;
  assert.ok(cond, mensagem);
}

// ---------------------------------------------------------------------------
// Casos à mão

{
  const saida = [
    'C:/dev/Nyx/x.nyx:4:8: erro: \'P\' não tem o campo \'z\'',
    '  4 | print(p.z)',
    '    |        ^',
    '',
  ].join('\r\n');
  const e = analise.lerErrosCompilacao(saida, 'D:/outra');
  assert.deepStrictEqual(e, [
    { arquivo: 'C:/dev/Nyx/x.nyx', linha: 4, coluna: 8, mensagem: '\'P\' não tem o campo \'z\'', trecho: 'print(p.z)' },
  ]);
  conferidos++;
}
{
  const e = analise.lerErrosCompilacao('modulos/com_erro.nyx:3:5: erro: esta função devolve int, mas este valor é str\n  3 |     return "x"\n    |     ^\n', '/projeto');
  ok(e.length === 1 && e[0].arquivo === path.resolve('/projeto', 'modulos/com_erro.nyx'), 'caminho relativo vira absoluto');
  ok(e[0].trecho === '    return "x"', 'trecho guarda a indentação');
}
{
  const e = analise.lerErrosCompilacao("erro: não consegui ler 'x.nyx': arquivo não encontrado\n");
  ok(e.length === 1 && e[0].arquivo === null && e[0].linha === 1, 'erro sem posição');
}
{
  const e = analise.lerErrosCompilacao('a.nyx:10:3: erro: mensagem com a.nyx:1:2: no meio\n');
  ok(e[0].arquivo === 'a.nyx' && e[0].linha === 10 && e[0].coluna === 3, 'o primeiro :linha:coluna: é o que vale');
  ok(e[0].mensagem === 'mensagem com a.nyx:1:2: no meio', 'mensagem inteira');
}
{
  const e = analise.lerErrosExecucao('saída normal\nerro na linha 2: divisão por zero\n');
  assert.deepStrictEqual(e, [{ arquivo: null, linha: 2, mensagem: 'divisão por zero' }]);
  conferidos++;
  const m = analise.lerErrosExecucao('erro em lista.nyx, linha 3: índice 2 fora da lista de tamanho 2\r\n');
  assert.deepStrictEqual(m, [{ arquivo: 'lista.nyx', linha: 3, mensagem: 'índice 2 fora da lista de tamanho 2' }]);
  conferidos++;
}
{
  // colunas: o compilador conta caracteres; o VS Code, unidades UTF-16
  ok(analise.colunaParaUtf16('abc', 1) === 0, 'coluna 1 -> 0');
  ok(analise.colunaParaUtf16('ação = 1', 6) === 5, 'acentos contam 1 nos dois');
  ok(analise.colunaParaUtf16('s = "😀" + x', 10) === 10, 'emoji conta 2 no VS Code');
  ok(analise.colunaParaUtf16('ab', 5) === 4, 'depois do fim da linha');
}
{
  const arquivos = {
    [path.resolve('/p/main.nyx')]: 'import util.textos\nimport lista\nprint(1)\n',
    [path.resolve('/p/util/textos.nyx')]: '  import lista  # de novo\nfunc f():\n    pass\n',
    [path.resolve('/p/lista.nyx')]: 'func g():\n    pass\n',
  };
  const lidos = analise.arquivosDoPrograma('/p/main.nyx', (c) => (c in arquivos ? arquivos[c] : null));
  assert.deepStrictEqual(lidos, [path.resolve('/p/main.nyx'), path.resolve('/p/util/textos.nyx'), path.resolve('/p/lista.nyx')]);
  conferidos++;
  ok(analise.importsDe('# import x\nimport a.b\n  import c # d\n').join(',') === 'a.b,c', 'imports');
}
{
  ok(analise.nomeExecutavel('C:/a/b.nyx', 'win32') === 'C:/a/b.exe', 'exe no Windows');
  ok(analise.nomeExecutavel('/a/b.nyx', 'linux') === '/a/b', 'sem extensão no Linux');
  ok(analise.nomeExecutavel('/a/b.txt', 'linux') === '/a/b.txt.out', 'nunca sobrescreve o código');
}
const manuais = conferidos;

// ---------------------------------------------------------------------------
// Erros de compilação reais

function acharCompilador() {
  const candidatos = [
    process.env.NYX,
    path.join(REPO, 'lang', 'target', 'release', process.platform === 'win32' ? 'nyx.exe' : 'nyx'),
  ].filter(Boolean);
  return candidatos.find((c) => fs.existsSync(c)) || null;
}

const nyx = acharCompilador();
let compilados = 0;
if (!nyx) {
  console.log('AVISO: compilador não encontrado (construa com cd lang && cargo build --release); pulei os erros reais de compilação');
} else {
  const pasta = path.join(REPO, 'lang', 'tests', 'err');
  for (const nome of fs.readdirSync(pasta).filter((n) => n.endsWith('.nyx')).sort()) {
    const r = cp.spawnSync(nyx, ['ir', nome], { cwd: pasta, encoding: 'utf8' });
    ok(r.status === 1, `${nome}: nyx ir devia falhar (saiu com ${r.status})`);
    const erros = analise.lerErrosCompilacao(r.stderr, pasta);
    ok(erros.length >= 1, `${nome}: nenhum erro lido de ${JSON.stringify(r.stderr)}`);
    for (const e of erros) {
      ok(e.arquivo !== null, `${nome}: erro sem arquivo: ${e.mensagem}`);
      ok(fs.existsSync(e.arquivo), `${nome}: o arquivo ${e.arquivo} não existe`);
      const linhas = fs.readFileSync(e.arquivo, 'utf8').split(/\r?\n/);
      ok(e.linha >= 1 && e.linha <= linhas.length, `${nome}: linha ${e.linha} fora do arquivo`);
      ok(e.trecho === linhas[e.linha - 1], `${nome}: trecho ${JSON.stringify(e.trecho)} não é a linha ${e.linha}`);
      const col = analise.colunaParaUtf16(linhas[e.linha - 1], e.coluna);
      ok(col >= 0 && col <= linhas[e.linha - 1].length + 1, `${nome}: coluna ${e.coluna} fora da linha`);
      ok(e.mensagem.length > 0, `${nome}: mensagem vazia`);
    }
    compilados++;
  }
  // E um arquivo certo não dá erro nenhum.
  const certo = cp.spawnSync(nyx, ['ir', 'enums.nyx'], { cwd: path.join(REPO, 'lang', 'tests', 'ok'), encoding: 'utf8' });
  ok(certo.status === 0 && analise.lerErrosCompilacao(certo.stderr).length === 0, 'arquivo certo sem erros');
}

// ---------------------------------------------------------------------------
// Erros de execução reais (as saídas esperadas dos testes)

const pastaFalha = path.join(REPO, 'lang', 'tests', 'falha');
let execucoes = 0;
for (const nome of fs.readdirSync(pastaFalha).filter((n) => n.endsWith('.erro')).sort()) {
  const saida = fs.readFileSync(path.join(pastaFalha, nome), 'utf8');
  const principal = path.join(pastaFalha, nome.replace(/\.erro$/, '.nyx'));
  const erros = analise.lerErrosExecucao(saida);
  if (/^erro: /.test(saida)) {
    // erro sem linha (a pilha estourou): fica só no terminal
    ok(erros.length === 0, `${nome}: erro sem linha não devia virar diagnóstico`);
    execucoes++;
    continue;
  }
  ok(erros.length === 1, `${nome}: devia ter 1 erro, tem ${erros.length}`);
  const e = erros[0];
  let arquivo = principal;
  if (e.arquivo !== null) {
    const todos = analise.arquivosDoPrograma(principal, (c) => (fs.existsSync(c) ? fs.readFileSync(c, 'utf8') : null));
    arquivo = todos.find((a) => path.basename(a) === e.arquivo);
    ok(arquivo, `${nome}: não achei ${e.arquivo} nos imports`);
  }
  const linhas = fs.readFileSync(arquivo, 'utf8').split(/\r?\n/);
  ok(e.linha >= 1 && e.linha <= linhas.length && linhas[e.linha - 1].trim() !== '', `${nome}: linha ${e.linha} não tem código`);
  execucoes++;
}

console.log(`casos à mão: ${manuais} conferências`);
console.log(`erros de compilação reais: ${compilados} arquivos de lang/tests/err`);
console.log(`erros de execução reais: ${execucoes} saídas de lang/tests/falha`);
console.log(`análise: tudo certo (${conferidos} conferências)`);
