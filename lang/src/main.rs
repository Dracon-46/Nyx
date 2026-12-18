//! nyx — compilador da linguagem Nyx.
//!
//! Uso:
//!   nyx run   arquivo.nyx            compila e executa
//!   nyx build arquivo.nyx [-o saida] gera o executável (--portatil: para
//!                                    qualquer x86-64, não só esta máquina)
//!   nyx ir    arquivo.nyx            mostra o LLVM IR gerado
//!   nyx tokens arquivo.nyx           mostra os tokens (para conferir o lexer em Nyx)
//!   nyx ast    arquivo.nyx           mostra a árvore (para conferir o parser em Nyx)

mod adianta;
mod ast;
mod checker;
mod codegen;
mod dump;
mod error;
mod intercala;
mod lexer;
mod loader;
mod parser;
mod ponteiros;
mod pure;
mod rapido;

use std::path::{Path, PathBuf};
use std::process::{Command, exit};

/// Tamanho da pilha do programa gerado, em MB (veja protege_pilha no runtime).
const PILHA_MB: u64 = 64;

const RUNTIME_C: &str = include_str!("../runtime/nyx_rt.c");

fn usage() -> ! {
    eprintln!(
        "Nyx v0\n\nuso:\n  nyx run   <arquivo.nyx> [argumentos...]\n  nyx build <arquivo.nyx> [-o saida] [--portatil]\n  nyx ir    <arquivo.nyx>\n  nyx tokens <arquivo.nyx>\n  nyx ast    <arquivo.nyx>"
    );
    exit(2);
}

/// Etapas 1 a 4: leitor e parser (de cada arquivo, no carregador) ->
/// verificador -> gerador.
fn compile_to_ir(path: &str) -> String {
    let (sources, prog) = match loader::load(Path::new(path)) {
        Ok(x) => x,
        Err(msg) => {
            eprint!("{}", msg);
            exit(1);
        }
    };
    match checker::check(&prog) {
        Ok(checked) => codegen::generate(&prog, &checked, &sources.names()),
        Err(e) => {
            eprint!("{}", sources.render(&e));
            exit(1);
        }
    }
}

/// Mostra os tokens de um arquivo, um por linha: `linha:coluna tipo valor`.
/// O lexer escrito em Nyx (compilador/tokens.nyx) imprime no mesmo formato,
/// e compilador/testes/compara_tokens.sh compara os dois.
fn print_tokens(path: &str) {
    let src = read_source(path);
    match lexer::lex(&src) {
        Ok(tokens) => {
            for t in tokens {
                let (tipo, valor) = match &t.tok {
                    lexer::Tok::Int(v) => ("inteiro", Some(v.to_string())),
                    lexer::Tok::Float(v) => ("decimal", Some(float_repr(*v))),
                    lexer::Tok::Str(s) => ("texto", Some(escape(s))),
                    lexer::Tok::Ident(s) => ("nome", Some(s.clone())),
                    lexer::Tok::Newline => ("nova_linha", None),
                    lexer::Tok::Indent => ("recuo", None),
                    lexer::Tok::Dedent => ("fim_recuo", None),
                    lexer::Tok::Eof => ("fim", None),
                    other => (parser::symbol_text(other), None),
                };
                match valor {
                    Some(v) => println!("{}:{} {} {}", t.line, t.col, tipo, v),
                    None => println!("{}:{} {}", t.line, t.col, tipo),
                }
            }
        }
        Err(e) => {
            eprint!("{}", e.render(path, &src));
            exit(1);
        }
    }
}

/// Mostra a árvore de um arquivo só (sem seguir os import), no formato de
/// dump.rs. O parser escrito em Nyx (compilador/arvore.nyx) imprime no mesmo
/// formato, e compilador/testes/compara_arvores.sh compara os dois.
fn print_ast(path: &str) {
    let src = read_source(path);
    let prog = lexer::lex(&src).and_then(|tokens| parser::parse(tokens, 0));
    match prog {
        Ok(prog) => print!("{}", dump::program(&prog)),
        Err(e) => {
            eprint!("{}", e.render(path, &src));
            exit(1);
        }
    }
}

fn read_source(path: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("erro: não consegui ler '{}': {}", path, e);
            exit(1);
        }
    }
}

/// Número decimal escrito como o `repr` do Python (e o `str()` da Nyx): o
/// Rust escreve `1e-5` e `1e16`; o Python, `1e-05` e `1e+16`.
fn float_repr(v: f64) -> String {
    let s = format!("{:?}", v);
    match s.split_once('e') {
        Some((mantissa, exp)) => {
            let e: i32 = exp.parse().unwrap_or(0);
            let sinal = if e < 0 { '-' } else { '+' };
            format!("{}e{}{:02}", mantissa, sinal, e.abs())
        }
        None => s,
    }
}

/// Texto com \n, \t, \\, \" e \0 escritos com barra, numa linha só.
fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out
}

/// Entrega o IR e o runtime ao clang, que otimiza e gera o executável.
///
/// O IR do programa é otimizado duas vezes. Na primeira, o LLVM descobre
/// coisas que só aparecem depois de colar funções umas nas outras (contas
/// iguais, como (n - 1) - 2 e (n - 2) - 1, que viram n - 3); na segunda, ele
/// usa isso para juntar chamadas repetidas a funções puras. Em fib(40), isso
/// é a diferença entre ~25 ms e ~300 ms.
///
/// `nativo`: usa todas as instruções do processador desta máquina (AVX2,
/// AVX-512...), como `-march=native`. O `nyx run` sempre usa, porque o
/// programa roda onde foi compilado. O `nyx build` também, a não ser com
/// `--portatil`, para o executável rodar em qualquer x86-64.
fn link(ir: &str, out: &Path, nativo: bool) {
    let cpu: &[&str] = if nativo { &["-march=native"] } else { &[] };
    let dir = std::env::temp_dir().join(format!("nyx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("não consegui criar a pasta temporária");
    let ll = dir.join("program.ll");
    let rt = dir.join("nyx_rt.c");
    std::fs::write(&ll, ir).expect("não consegui gravar o IR");
    std::fs::write(&rt, RUNTIME_C).expect("não consegui gravar o runtime");
    let bc = dir.join("program.bc");
    let first = Command::new("clang")
        .args(["-O2", "-Wno-override-module", "-c", "-emit-llvm"])
        .args(cpu)
        .arg("-o")
        .arg(&bc)
        .arg(&ll)
        .status();
    if !matches!(first, Ok(s) if s.success()) {
        let _ = std::fs::remove_dir_all(&dir);
        match first {
            Ok(_) => eprintln!(
                "erro: o clang não conseguiu otimizar o programa (isso é um bug do compilador)"
            ),
            Err(e) => eprintln!(
                "erro: não consegui rodar o clang: {} (o LLVM/clang está instalado?)",
                e
            ),
        }
        exit(1);
    }
    let mut cmd = Command::new("clang");
    // Na segunda passada, sem o vetorizador SLP (o que junta contas soltas,
    // fora de laços, em instruções de vetor). Depois de colar as funções umas
    // nas outras, ele achava que valia juntar contas como
    // `1.0 / float((i + j) * (i + j + 1) / 2 + i + 1)` de quatro voltas: mas
    // multiplicar int de 64 bits e converter para float, em vetor, custa
    // muitas instruções sem AVX-512, e o laço ficava 15% mais lento
    // (bench/espectral). O vetorizador de laços continua ligado, e o SLP
    // também, na primeira passada.
    cmd.args(["-O2", "-Wno-override-module", "-fno-slp-vectorize"]);
    cmd.args(cpu);
    // Proteções do executável (valem para o runtime em C; o código gerado
    // pela Nyx já confere índices, contas e memória por conta própria):
    // - stack-protector: detecta escrita além do fim de um vetor na pilha;
    cmd.arg("-fstack-protector-strong");
    if cfg!(target_os = "linux") {
        // - clash-protection: uma pilha que cresce muito não pula a página de
        //   guarda e cai em outra memória;
        // - FORTIFY: memcpy, snprintf... conferem o tamanho do destino;
        // - PIE: o programa fica num endereço sorteado a cada execução (ASLR);
        // - relro/now: a tabela de funções do sistema fica só de leitura;
        // - noexecstack: a pilha não pode ser executada.
        cmd.args([
            "-fstack-clash-protection",
            "-D_FORTIFY_SOURCE=2",
            "-fPIE",
            "-pie",
            "-Wl,-z,relro",
            "-Wl,-z,now",
            "-Wl,-z,noexecstack",
        ]);
        if cfg!(target_arch = "x86_64") {
            // - cf-protection: marca os destinos válidos de saltos (Intel CET).
            cmd.arg("-fcf-protection=full");
        }
    }
    // No Windows, o linker já liga por padrão ASLR (DYNAMICBASE e
    // HIGHENTROPYVA) e a pilha e os dados não executáveis (NXCOMPAT).
    if cfg!(windows) {
        // Pilha de 64 MB em vez de 1 MB: a recursão vai 64 vezes mais fundo
        // (soma(n) de 1 milhão de níveis, por exemplo). É só endereço
        // reservado: a memória é ocupada conforme a pilha cresce. No Linux,
        // o runtime pede o mesmo tamanho ao começar (protege_pilha).
        cmd.arg(format!("-Wl,/STACK:{}", PILHA_MB << 20));
    }
    cmd.arg("-o").arg(out).arg(&bc).arg(&rt);
    // No Linux a matemática (isnan, isinf) fica numa biblioteca separada, a libm.
    // No Windows ela já faz parte da biblioteca C padrão, e "-lm" não existe.
    // (no Windows o shell32.dll, que lê os argumentos em UTF-8, é carregado
    // pelo runtime só quando o programa chama args())
    if !cfg!(windows) {
        cmd.arg("-lm");
    }
    let status = cmd.status();
    let _ = std::fs::remove_dir_all(&dir);
    match status {
        Ok(s) if s.success() => {}
        Ok(_) => {
            eprintln!("erro: o clang não conseguiu gerar o programa (isso é um bug do compilador)");
            exit(1);
        }
        Err(e) => {
            eprintln!(
                "erro: não consegui rodar o clang: {} (o LLVM/clang está instalado?)",
                e
            );
            exit(1);
        }
    }
}

fn main() {
    // O compilador percorre a árvore do programa com recursão: roda numa
    // thread com pilha de 1 GB (só endereço reservado; a memória é ocupada
    // conforme a pilha cresce), para expressões grandes geradas por programas
    // caberem. O parser recusa as fundas demais (veja ANINHADO_MAX).
    let t = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(compilador)
        .expect("não consegui criar a thread do compilador");
    if t.join().is_err() {
        exit(101);
    }
}

fn compilador() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        usage();
    }
    let (cmd, file) = (args[0].as_str(), args[1].as_str());
    match cmd {
        "ir" => print!("{}", compile_to_ir(file)),
        "tokens" => print_tokens(file),
        "ast" => print_ast(file),
        "build" => {
            let out = match args.iter().position(|a| a == "-o") {
                Some(i) if i + 1 < args.len() => PathBuf::from(&args[i + 1]),
                Some(_) => usage(),
                None => PathBuf::from(Path::new(file).file_stem().unwrap_or_default()),
            };
            let ir = compile_to_ir(file);
            link(&ir, &out, !args.iter().any(|a| a == "--portatil"));
        }
        "run" => {
            let ir = compile_to_ir(file);
            let exe = std::env::temp_dir().join(format!("nyx-run-{}", std::process::id()));
            link(&ir, &exe, true);
            // o que vem depois do arquivo vai para o programa: args()
            let status = Command::new(&exe).args(&args[2..]).status();
            let _ = std::fs::remove_file(&exe);
            match status {
                Ok(s) => exit(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("erro: não consegui rodar o programa: {}", e);
                    exit(1);
                }
            }
        }
        _ => usage(),
    }
}
