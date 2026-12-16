//! nyx — compilador da linguagem Nyx.
//!
//! Uso:
//!   nyx run   arquivo.nyx            compila e executa
//!   nyx build arquivo.nyx [-o saida] gera o executável
//!   nyx ir    arquivo.nyx            mostra o LLVM IR gerado

mod ast;
mod checker;
mod codegen;
mod error;
mod lexer;
mod parser;

use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const RUNTIME_C: &str = include_str!("../runtime/nyx_rt.c");

fn usage() -> ! {
    eprintln!("Nyx v0\n\nuso:\n  nyx run   <arquivo.nyx>\n  nyx build <arquivo.nyx> [-o saida]\n  nyx ir    <arquivo.nyx>");
    exit(2);
}

/// Etapas 1 a 4: leitor -> parser -> verificador -> gerador.
fn compile_to_ir(path: &str) -> String {
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read '{}': {}", path, e);
            exit(1);
        }
    };
    let result = lexer::lex(&src)
        .and_then(parser::parse)
        .and_then(|prog| checker::check(&prog).map(|c| (prog, c)));
    match result {
        Ok((prog, checked)) => codegen::generate(&prog, &checked),
        Err(e) => {
            eprint!("{}", e.render(path, &src));
            exit(1);
        }
    }
}

/// Entrega o IR e o runtime ao clang, que otimiza e gera o executável.
fn link(ir: &str, out: &Path) {
    let dir = std::env::temp_dir().join(format!("nyx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("cannot create temp dir");
    let ll = dir.join("program.ll");
    let rt = dir.join("nyx_rt.c");
    std::fs::write(&ll, ir).expect("cannot write IR");
    std::fs::write(&rt, RUNTIME_C).expect("cannot write runtime");
    let mut cmd = Command::new("clang");
    cmd.args(["-O2", "-Wno-override-module", "-o"]).arg(out).arg(&ll).arg(&rt);
    // No Linux a matemática (isnan, isinf) fica numa biblioteca separada, a libm.
    // No Windows ela já faz parte da biblioteca C padrão, e "-lm" não existe.
    if !cfg!(windows) {
        cmd.arg("-lm");
    }
    let status = cmd.status();
    let _ = std::fs::remove_dir_all(&dir);
    match status {
        Ok(s) if s.success() => {}
        Ok(_) => {
            eprintln!("error: clang failed to build the program (this is a compiler bug)");
            exit(1);
        }
        Err(e) => {
            eprintln!("error: could not run clang: {} (is LLVM/clang installed?)", e);
            exit(1);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        usage();
    }
    let (cmd, file) = (args[0].as_str(), args[1].as_str());
    match cmd {
        "ir" => print!("{}", compile_to_ir(file)),
        "build" => {
            let out = match args.iter().position(|a| a == "-o") {
                Some(i) if i + 1 < args.len() => PathBuf::from(&args[i + 1]),
                Some(_) => usage(),
                None => PathBuf::from(Path::new(file).file_stem().unwrap_or_default()),
            };
            let ir = compile_to_ir(file);
            link(&ir, &out);
        }
        "run" => {
            let ir = compile_to_ir(file);
            let exe = std::env::temp_dir().join(format!("nyx-run-{}", std::process::id()));
            link(&ir, &exe);
            let status = Command::new(&exe).status();
            let _ = std::fs::remove_file(&exe);
            match status {
                Ok(s) => exit(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("error: could not run program: {}", e);
                    exit(1);
                }
            }
        }
        _ => usage(),
    }
}
