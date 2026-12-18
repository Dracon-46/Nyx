// Leitura das mensagens do compilador e dos programas Nyx.
//
// Este arquivo não usa a API do VS Code: só transforma texto em objetos
// simples. Assim ele pode ser testado com o Node puro (veja testes/).

'use strict';

const path = require('path');

// Erro de compilação, como o compilador escreve (lang/src/error.rs):
//
//   caminho/arquivo.nyx:4:8: erro: 'P' não tem o campo 'z'
//     4 | print(p.z)
//       |        ^
//
// O caminho pode ter dois-pontos (C:/dev/x.nyx no Windows), por isso a
// primeira parte é "o menor trecho que ainda deixa :linha:coluna: erro: depois".
const RE_ERRO_COMPILACAO = /^(.+?):(\d+):(\d+): erro: (.*)$/;

// Erro sem posição (por exemplo "erro: não consegui ler 'x.nyx': ...").
const RE_ERRO_SOLTO = /^erro: (.*)$/;

// Erros que o programa mostra enquanto roda (lang/runtime/nyx_rt.c):
//   erro na linha 3: índice 3 fora do texto de tamanho 3
//   erro em lista.nyx, linha 3: índice 2 fora da lista de tamanho 2
const RE_ERRO_EXECUCAO = /^erro (?:na linha (\d+)|em (.+?), linha (\d+)): (.*)$/;

/**
 * Lê a saída de erro de `nyx ir`, `nyx build` ou `nyx run` e devolve os
 * erros de compilação encontrados.
 *
 * @param {string} saida texto do stderr
 * @param {string} [pasta] pasta em que o compilador rodou, para transformar
 *   caminhos relativos em absolutos
 * @returns {{arquivo: string|null, linha: number, coluna: number,
 *   mensagem: string, trecho: string|null}[]} linha e coluna começam em 1;
 *   `arquivo` é null quando o erro não diz onde aconteceu
 */
function lerErrosCompilacao(saida, pasta) {
  const linhas = String(saida).split(/\r?\n/);
  const erros = [];
  for (let i = 0; i < linhas.length; i++) {
    const texto = linhas[i];
    const m = RE_ERRO_COMPILACAO.exec(texto);
    if (m) {
      let arquivo = m[1];
      if (pasta && !path.isAbsolute(arquivo)) {
        arquivo = path.resolve(pasta, arquivo);
      }
      // A linha seguinte mostra o código: "  4 | print(p.z)".
      let trecho = null;
      const seguinte = linhas[i + 1];
      const t = seguinte !== undefined ? /^\s*\d+ \| (.*)$/.exec(seguinte) : null;
      if (t) {
        trecho = t[1];
      }
      erros.push({
        arquivo,
        linha: Number(m[2]),
        coluna: Number(m[3]),
        mensagem: m[4],
        trecho,
      });
      continue;
    }
    const s = RE_ERRO_SOLTO.exec(texto);
    if (s) {
      erros.push({ arquivo: null, linha: 1, coluna: 1, mensagem: s[1], trecho: null });
    }
  }
  return erros;
}

/**
 * Lê a saída de erro de um programa Nyx que parou e devolve onde ele parou.
 *
 * @param {string} saida texto do stderr do programa
 * @returns {{arquivo: string|null, linha: number, mensagem: string}[]}
 *   `arquivo` é null quando o erro foi no arquivo principal; senão, é o nome
 *   curto do arquivo ("lista.nyx")
 */
function lerErrosExecucao(saida) {
  const erros = [];
  for (const texto of String(saida).split(/\r?\n/)) {
    const m = RE_ERRO_EXECUCAO.exec(texto);
    if (!m) {
      continue;
    }
    if (m[1] !== undefined) {
      erros.push({ arquivo: null, linha: Number(m[1]), mensagem: m[4] });
    } else {
      erros.push({ arquivo: m[2], linha: Number(m[3]), mensagem: m[4] });
    }
  }
  return erros;
}

/**
 * O compilador conta as colunas em caracteres (cada letra acentuada conta
 * 1); o VS Code conta em unidades UTF-16 (um emoji conta 2). Converte a
 * coluna do compilador (começando em 1) para a posição do VS Code
 * (começando em 0) naquela linha.
 *
 * @param {string} textoLinha texto da linha no editor
 * @param {number} coluna coluna do compilador, começando em 1
 * @returns {number}
 */
function colunaParaUtf16(textoLinha, coluna) {
  let pos = 0;
  let caracteres = 0;
  while (caracteres < coluna - 1 && pos < textoLinha.length) {
    const codigo = textoLinha.codePointAt(pos);
    pos += codigo > 0xffff ? 2 : 1;
    caracteres++;
  }
  // Colunas além do fim da linha (por exemplo, "faltou fechar o parêntese"
  // no fim do arquivo) ficam no fim da linha.
  return pos + Math.max(0, coluna - 1 - caracteres);
}

/**
 * Os arquivos que um programa importa, direta ou indiretamente, para achar
 * "lista.nyx" quando um erro em tempo de execução cita só o nome curto.
 * Como no compilador, os imports partem sempre da pasta do arquivo principal.
 *
 * @param {string} principal caminho do arquivo principal
 * @param {(caminho: string) => string|null} ler devolve o texto de um arquivo
 *   ou null se ele não existir
 * @returns {string[]} caminhos absolutos, o principal primeiro
 */
function arquivosDoPrograma(principal, ler) {
  const pasta = path.dirname(principal);
  const vistos = new Set();
  const fila = [path.resolve(principal)];
  const lista = [];
  while (fila.length > 0) {
    const atual = fila.shift();
    const chave = process.platform === 'win32' ? atual.toLowerCase() : atual;
    if (vistos.has(chave)) {
      continue;
    }
    vistos.add(chave);
    const texto = ler(atual);
    if (texto === null) {
      continue;
    }
    lista.push(atual);
    for (const nome of importsDe(texto)) {
      fila.push(path.resolve(pasta, ...nome.split('.')) + '.nyx');
    }
  }
  return lista;
}

/**
 * Os módulos citados nos `import` de um texto ("util.textos").
 * @param {string} texto
 * @returns {string[]}
 */
function importsDe(texto) {
  const nomes = [];
  const re = /^[ \t]*import[ \t]+([^\s#]+)/gm;
  let m;
  while ((m = re.exec(texto)) !== null) {
    nomes.push(m[1]);
  }
  return nomes;
}

/**
 * Nome do executável que `nyx build` deve gerar para um arquivo .nyx: o
 * mesmo caminho sem o .nyx (com .exe no Windows).
 * @param {string} arquivo
 * @param {string} [plataforma]
 * @returns {string}
 */
function nomeExecutavel(arquivo, plataforma) {
  const p = plataforma || process.platform;
  if (p === 'win32') {
    return arquivo.replace(/\.nyx$/i, '') + '.exe';
  }
  // Sem a extensão .nyx, tirar "a extensão" daria o próprio arquivo do
  // código: nesse caso o executável ganha ".out".
  return /\.nyx$/i.test(arquivo) ? arquivo.replace(/\.nyx$/i, '') : arquivo + '.out';
}

module.exports = {
  lerErrosCompilacao,
  lerErrosExecucao,
  colunaParaUtf16,
  arquivosDoPrograma,
  importsDe,
  nomeExecutavel,
};
