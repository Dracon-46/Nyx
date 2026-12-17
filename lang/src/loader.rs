//! Carregador: lê o arquivo principal e os que ele importa e junta tudo num
//! programa só. Como no Python, os imports partem da pasta do arquivo
//! principal, qualquer que seja o arquivo que importa: `import nome` carrega
//! `nome.nyx` e `import pasta.nome` carrega `pasta/nome.nyx`.
//!
//! Posições globais (a mesma ideia do rustc): cada arquivo recebe uma faixa
//! própria de linhas. O principal usa as linhas 1, 2, 3...; o primeiro
//! importado, 1_000_001, 1_000_002...; o segundo, 2_000_001... Assim o resto
//! do compilador não precisa saber de qual arquivo veio cada pedaço: só na
//! hora de mostrar um erro a linha é traduzida de volta para (arquivo, linha).
//! O programa gerado leva a lista de arquivos para fazer o mesmo com os erros
//! que acontecem enquanto ele roda.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::ast::Program;
use crate::error::CompileError;
use crate::{lexer, parser};

/// Tamanho da faixa de linhas de cada arquivo. O runtime em C usa o mesmo
/// número (NYX_LINHAS_POR_ARQUIVO).
pub const LINES_PER_FILE: usize = 1_000_000;

pub struct SourceFile {
    /// Caminho como foi achado (para as mensagens de erro).
    pub path: PathBuf,
    pub src: String,
}

/// Os arquivos do programa; a posição na lista é o número do arquivo.
pub struct Sources {
    pub files: Vec<SourceFile>,
}

impl Sources {
    /// Mostra o erro com o arquivo, a linha local e o trecho do código.
    pub fn render(&self, e: &CompileError) -> String {
        let k = (e.line / LINES_PER_FILE).min(self.files.len() - 1);
        let f = &self.files[k];
        let local = CompileError::new(e.line - k * LINES_PER_FILE, e.col, e.msg.clone());
        local.render(&show(&f.path), &f.src)
    }

    /// Nome curto de cada arquivo ("lexer.nyx"), para os erros em tempo de
    /// execução.
    pub fn names(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|f| {
                f.path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect()
    }
}

/// Carrega o programa a partir do arquivo principal. Em caso de erro,
/// devolve a mensagem já pronta para mostrar.
pub fn load(main: &Path) -> Result<(Sources, Program), String> {
    let src = std::fs::read_to_string(main)
        .map_err(|e| format!("erro: não consegui ler '{}': {}\n", main.display(), e))?;
    let mut sources = Sources {
        files: vec![SourceFile {
            path: main.to_path_buf(),
            src,
        }],
    };
    // arquivos já carregados, pelo caminho completo (cada um entra uma vez só)
    let mut seen = HashSet::new();
    if let Ok(c) = main.canonicalize() {
        seen.insert(c);
    }
    let mut prog = Program {
        structs: Vec::new(),
        enums: Vec::new(),
        fns: Vec::new(),
        main: Vec::new(),
        imports: Vec::new(),
        expr_count: 0,
    };
    let dir = main.parent().map(Path::to_path_buf).unwrap_or_default();
    // A lista cresce enquanto é percorrida: cada import novo entra no fim.
    let mut k = 0;
    while k < sources.files.len() {
        let part = parse_file(&sources, k, prog.expr_count).map_err(|e| sources.render(&e))?;
        prog.expr_count = part.expr_count;
        if k > 0
            && let Some(s) = part.main.first()
        {
            let e = CompileError::new(
                s.line,
                s.col,
                "um arquivo importado só pode ter func, struct, enum e import; \
                 os comandos soltos ficam no arquivo principal",
            );
            return Err(sources.render(&e));
        }
        for (name, line, col) in &part.imports {
            // pasta.nome -> pasta/nome.nyx
            let mut path = dir.clone();
            path.extend(name.split('.'));
            path.set_extension("nyx");
            let not_found = |e: std::io::Error| {
                sources.render(&CompileError::new(
                    *line,
                    *col,
                    format!("não consegui abrir '{}' para importar: {}", show(&path), e),
                ))
            };
            let canon = path.canonicalize().map_err(not_found)?;
            if !seen.insert(canon) {
                continue;
            }
            let src = std::fs::read_to_string(&path).map_err(not_found)?;
            sources.files.push(SourceFile { path, src });
        }
        prog.structs.extend(part.structs);
        prog.enums.extend(part.enums);
        prog.fns.extend(part.fns);
        if k == 0 {
            prog.main = part.main;
        }
        k += 1;
    }
    Ok((sources, prog))
}

/// Caminho para mostrar, sempre com `/` (o Windows também aceita).
fn show(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Lê e analisa o arquivo k, com as linhas já na faixa dele e os ids das
/// expressões continuando de `first_id`.
fn parse_file(sources: &Sources, k: usize, first_id: usize) -> Result<Program, CompileError> {
    let base = k * LINES_PER_FILE;
    let shift = |mut e: CompileError| {
        e.line += base;
        e
    };
    let src = &sources.files[k].src;
    if src.lines().count() >= LINES_PER_FILE {
        return Err(CompileError::new(
            base + 1,
            1,
            format!(
                "um arquivo pode ter no máximo {} linhas",
                LINES_PER_FILE - 1
            ),
        ));
    }
    let mut tokens = lexer::lex(src).map_err(shift)?;
    for t in &mut tokens {
        t.line += base;
    }
    parser::parse(tokens, first_id)
}
