//! Gerador de código: transforma a árvore verificada em LLVM IR (texto).
//! O clang/LLVM depois otimiza e gera o binário nativo.
//!
//! Estratégia simples e robusta: cada variável vira um `alloca` no começo da
//! função; o otimizador do LLVM (mem2reg) promove tudo para registradores.

use std::collections::HashMap;
use std::fmt::Write;

use crate::ast::*;
use crate::checker::{Checked, MAIN};

pub fn generate(prog: &Program, checked: &Checked) -> String {
    let mut g = Gen {
        checked,
        out: String::new(),
        strings: Vec::new(),
        tmp: 0,
        label: 0,
        cur_block: String::new(),
        terminated: false,
        vars: HashMap::new(),
        loops: Vec::new(),
        ret_ty: Type::Unit,
        is_main: false,
    };
    let mut body = String::new();
    for f in &prog.fns {
        g.function(f);
        body.push_str(&std::mem::take(&mut g.out));
    }
    g.main_function(&prog.main);
    body.push_str(&std::mem::take(&mut g.out));

    let mut ir = String::new();
    ir.push_str("; gerado pelo compilador Nyx v0\n\n");
    for (i, s) in g.strings.iter().enumerate() {
        let (lit, len) = encode_string(s);
        let _ = writeln!(ir, "@.str.{} = private unnamed_addr constant [{} x i8] c\"{}\"", i, len, lit);
    }
    ir.push_str(RUNTIME_DECLS);
    ir.push('\n');
    ir.push_str(&body);
    ir
}

const RUNTIME_DECLS: &str = "
declare void @nyx_print_i64(i64)
declare void @nyx_print_f64(double)
declare void @nyx_print_bool(i1)
declare void @nyx_print_str(ptr)
declare void @nyx_print_sep()
declare void @nyx_print_end()
";

fn llty(t: Type) -> &'static str {
    match t {
        Type::I64 => "i64",
        Type::F64 => "double",
        Type::Bool => "i1",
        Type::Str => "ptr",
        Type::Unit => "void",
    }
}

fn zero(t: Type) -> &'static str {
    match t {
        Type::I64 => "0",
        Type::F64 => "0.0",
        Type::Bool => "false",
        Type::Str => "null",
        Type::Unit => "",
    }
}

fn fn_symbol(name: &str) -> String {
    format!("@\"nyx_fn_{}\"", name)
}

fn encode_string(s: &str) -> (String, usize) {
    let mut out = String::new();
    let bytes = s.as_bytes();
    for &b in bytes {
        if (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\' {
            out.push(b as char);
        } else {
            let _ = write!(out, "\\{:02X}", b);
        }
    }
    out.push_str("\\00");
    (out, bytes.len() + 1)
}

/// Um valor já calculado: o texto do operando LLVM e seu tipo.
#[derive(Clone)]
struct Val {
    op: String,
    ty: Type,
}

struct Gen<'a> {
    checked: &'a Checked,
    out: String,
    strings: Vec<String>,
    tmp: usize,
    label: usize,
    cur_block: String,
    terminated: bool,
    vars: HashMap<String, (String, Type)>,
    loops: Vec<(String, String)>, // (rótulo do teste, rótulo de saída)
    ret_ty: Type,
    is_main: bool,
}

impl<'a> Gen<'a> {
    fn new_tmp(&mut self) -> String {
        self.tmp += 1;
        format!("%t{}", self.tmp)
    }

    fn new_label(&mut self, hint: &str) -> String {
        self.label += 1;
        format!("{}{}", hint, self.label)
    }

    /// Emite uma instrução. Se o bloco atual já terminou (depois de return,
    /// break...), abre um bloco novo inalcançável para manter o IR válido.
    fn emit(&mut self, line: &str) {
        if self.terminated {
            let l = self.new_label("dead");
            self.start_block(&l);
        }
        let _ = writeln!(self.out, "  {}", line);
    }

    fn terminate(&mut self, line: &str) {
        self.emit(line);
        self.terminated = true;
    }

    fn start_block(&mut self, label: &str) {
        let _ = writeln!(self.out, "{}:", label);
        self.cur_block = label.to_string();
        self.terminated = false;
    }

    fn branch_to(&mut self, label: &str) {
        if !self.terminated {
            self.terminate(&format!("br label %{}", label));
        }
    }

    fn setup_locals(&mut self, fn_name: &str, params: &[(String, Type)]) {
        self.vars.clear();
        self.tmp = 0;
        self.start_block("entry");
        let locals = self.checked.locals.get(fn_name).cloned().unwrap_or_default();
        for (i, (name, ty)) in locals.iter().enumerate() {
            if self.vars.contains_key(name) {
                continue;
            }
            let slot = format!("%v{}", i);
            self.emit(&format!("{} = alloca {}", slot, llty(*ty)));
            self.emit(&format!("store {} {}, ptr {}", llty(*ty), zero(*ty), slot));
            self.vars.insert(name.clone(), (slot, *ty));
        }
        for (i, (name, ty)) in params.iter().enumerate() {
            let slot = &self.vars[name].0;
            let line = format!("store {} %p{}, ptr {}", llty(*ty), i, slot);
            self.emit(&line);
        }
    }

    fn function(&mut self, f: &FnDef) {
        let sig = &self.checked.sigs[&f.name];
        self.ret_ty = sig.ret;
        self.is_main = false;
        let params: Vec<String> =
            f.params.iter().enumerate().map(|(i, (_, t))| format!("{} %p{}", llty(*t), i)).collect();
        let _ = writeln!(self.out, "define {} {}({}) {{", llty(sig.ret), fn_symbol(&f.name), params.join(", "));
        self.setup_locals(&f.name, &f.params);
        self.block(&f.body);
        // fim da função sem return explícito
        if !self.terminated {
            if sig.ret == Type::Unit {
                self.terminate("ret void");
            } else {
                let line = format!("ret {} {}", llty(sig.ret), zero(sig.ret));
                self.terminate(&line);
            }
        }
        self.out.push_str("}\n\n");
    }

    fn main_function(&mut self, stmts: &[Stmt]) {
        self.ret_ty = Type::Unit;
        self.is_main = true;
        self.out.push_str("define i32 @main() {\n");
        self.setup_locals(MAIN, &[]);
        self.block(stmts);
        if !self.terminated {
            self.terminate("ret i32 0");
        }
        self.out.push_str("}\n");
    }

    fn block(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Assign { name, value, .. } => {
                let v = self.expr(value);
                let (slot, ty) = self.vars[name].clone();
                self.emit(&format!("store {} {}, ptr {}", llty(ty), v.op, slot));
            }
            StmtKind::Expr(e) => {
                self.expr(e);
            }
            StmtKind::If { branches, else_body } => {
                let end = self.new_label("endif");
                for (cond, body) in branches {
                    let c = self.expr(cond);
                    let then = self.new_label("then");
                    let next = self.new_label("else");
                    self.terminate(&format!("br i1 {}, label %{}, label %{}", c.op, then, next));
                    self.start_block(&then);
                    self.block(body);
                    self.branch_to(&end);
                    self.start_block(&next);
                }
                if let Some(b) = else_body {
                    self.block(b);
                }
                self.branch_to(&end);
                self.start_block(&end);
            }
            StmtKind::While { cond, body } => {
                let test = self.new_label("while");
                let body_l = self.new_label("body");
                let end = self.new_label("endwhile");
                self.branch_to(&test);
                self.start_block(&test);
                let c = self.expr(cond);
                self.terminate(&format!("br i1 {}, label %{}, label %{}", c.op, body_l, end));
                self.start_block(&body_l);
                self.loops.push((test.clone(), end.clone()));
                self.block(body);
                self.loops.pop();
                self.branch_to(&test);
                self.start_block(&end);
            }
            StmtKind::Return(value) => {
                if self.is_main {
                    self.terminate("ret i32 0");
                    return;
                }
                match value {
                    Some(e) => {
                        let v = self.expr(e);
                        self.terminate(&format!("ret {} {}", llty(v.ty), v.op));
                    }
                    None => self.terminate("ret void"),
                }
            }
            StmtKind::Break => {
                let end = self.loops.last().unwrap().1.clone();
                self.terminate(&format!("br label %{}", end));
            }
            StmtKind::Continue => {
                let test = self.loops.last().unwrap().0.clone();
                self.terminate(&format!("br label %{}", test));
            }
        }
    }

    fn ty_of(&self, e: &Expr) -> Type {
        self.checked.expr_types[e.id]
    }

    fn expr(&mut self, e: &Expr) -> Val {
        let ty = self.ty_of(e);
        match &e.kind {
            ExprKind::Int(v) => Val { op: v.to_string(), ty },
            ExprKind::Float(v) => Val { op: format!("0x{:016X}", v.to_bits()), ty },
            ExprKind::Bool(b) => Val { op: if *b { "true" } else { "false" }.into(), ty },
            ExprKind::Str(s) => {
                self.strings.push(s.clone());
                Val { op: format!("@.str.{}", self.strings.len() - 1), ty }
            }
            ExprKind::Var(name) => {
                let (slot, vty) = self.vars[name].clone();
                let t = self.new_tmp();
                self.emit(&format!("{} = load {}, ptr {}", t, llty(vty), slot));
                Val { op: t, ty: vty }
            }
            ExprKind::Unary(op, inner) => {
                let v = self.expr(inner);
                let t = self.new_tmp();
                match (op, v.ty) {
                    (UnOp::Neg, Type::F64) => self.emit(&format!("{} = fneg double {}", t, v.op)),
                    (UnOp::Neg, _) => self.emit(&format!("{} = sub i64 0, {}", t, v.op)),
                    (UnOp::Not, _) => self.emit(&format!("{} = xor i1 {}, true", t, v.op)),
                }
                Val { op: t, ty }
            }
            ExprKind::Binary(op, l, r) => self.binary(*op, l, r, ty),
            ExprKind::Call(name, args) => self.call(name, args, ty),
        }
    }

    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr, ty: Type) -> Val {
        use BinOp::*;
        if matches!(op, And | Or) {
            return self.short_circuit(op, l, r);
        }
        let a = self.expr(l);
        let b = self.expr(r);
        let t = self.new_tmp();
        let float = a.ty == Type::F64;
        let lt = llty(a.ty);
        let inst = match (op, float) {
            (Add, false) => format!("add i64 {}, {}", a.op, b.op),
            (Sub, false) => format!("sub i64 {}, {}", a.op, b.op),
            (Mul, false) => format!("mul i64 {}, {}", a.op, b.op),
            (Div, false) => format!("sdiv i64 {}, {}", a.op, b.op),
            (Rem, false) => format!("srem i64 {}, {}", a.op, b.op),
            (Add, true) => format!("fadd double {}, {}", a.op, b.op),
            (Sub, true) => format!("fsub double {}, {}", a.op, b.op),
            (Mul, true) => format!("fmul double {}, {}", a.op, b.op),
            (Div, true) => format!("fdiv double {}, {}", a.op, b.op),
            (Rem, true) => format!("frem double {}, {}", a.op, b.op),
            (cmp, false) => {
                let cc = match cmp {
                    Eq => "eq",
                    Ne => "ne",
                    Lt => "slt",
                    Le => "sle",
                    Gt => "sgt",
                    Ge => "sge",
                    _ => unreachable!(),
                };
                format!("icmp {} {} {}, {}", cc, lt, a.op, b.op)
            }
            (cmp, true) => {
                let cc = match cmp {
                    Eq => "oeq",
                    Ne => "une",
                    Lt => "olt",
                    Le => "ole",
                    Gt => "ogt",
                    Ge => "oge",
                    _ => unreachable!(),
                };
                format!("fcmp {} double {}, {}", cc, a.op, b.op)
            }
        };
        self.emit(&format!("{} = {}", t, inst));
        Val { op: t, ty }
    }

    /// `a and b` só avalia b se a for verdadeiro; `a or b` só se a for falso.
    fn short_circuit(&mut self, op: BinOp, l: &Expr, r: &Expr) -> Val {
        let a = self.expr(l);
        let from_left = self.cur_block.clone();
        let rhs = self.new_label("rhs");
        let end = self.new_label("logic");
        let (on_true, on_false, short_val) = if op == BinOp::And {
            (rhs.clone(), end.clone(), "false")
        } else {
            (end.clone(), rhs.clone(), "true")
        };
        self.terminate(&format!("br i1 {}, label %{}, label %{}", a.op, on_true, on_false));
        self.start_block(&rhs);
        let b = self.expr(r);
        let from_right = self.cur_block.clone();
        self.terminate(&format!("br label %{}", end));
        self.start_block(&end);
        let t = self.new_tmp();
        self.emit(&format!(
            "{} = phi i1 [ {}, %{} ], [ {}, %{} ]",
            t, short_val, from_left, b.op, from_right
        ));
        Val { op: t, ty: Type::Bool }
    }

    fn call(&mut self, name: &str, args: &[Expr], ty: Type) -> Val {
        match name {
            "print" => {
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.emit("call void @nyx_print_sep()");
                    }
                    let v = self.expr(a);
                    let f = match v.ty {
                        Type::I64 => "nyx_print_i64",
                        Type::F64 => "nyx_print_f64",
                        Type::Bool => "nyx_print_bool",
                        _ => "nyx_print_str",
                    };
                    self.emit(&format!("call void @{}({} {})", f, llty(v.ty), v.op));
                }
                self.emit("call void @nyx_print_end()");
                Val { op: String::new(), ty: Type::Unit }
            }
            "int" => {
                let v = self.expr(&args[0]);
                let t = self.new_tmp();
                self.emit(&format!("{} = fptosi double {} to i64", t, v.op));
                Val { op: t, ty }
            }
            "float" => {
                let v = self.expr(&args[0]);
                let t = self.new_tmp();
                self.emit(&format!("{} = sitofp i64 {} to double", t, v.op));
                Val { op: t, ty }
            }
            _ => {
                let vals: Vec<Val> = args.iter().map(|a| self.expr(a)).collect();
                let arglist: Vec<String> = vals.iter().map(|v| format!("{} {}", llty(v.ty), v.op)).collect();
                if ty == Type::Unit {
                    self.emit(&format!("call void {}({})", fn_symbol(name), arglist.join(", ")));
                    Val { op: String::new(), ty }
                } else {
                    let t = self.new_tmp();
                    self.emit(&format!("{} = call {} {}({})", t, llty(ty), fn_symbol(name), arglist.join(", ")));
                    Val { op: t, ty }
                }
            }
        }
    }
}
