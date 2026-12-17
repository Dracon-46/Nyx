//! `nyx ast arquivo.nyx`: mostra a árvore que o parser monta, como texto.
//!
//! Serve para conferir que o parser escrito em Nyx (compilador/parser.nyx)
//! monta exatamente a mesma árvore: compilador/arvore.nyx imprime no mesmo
//! formato, e compilador/testes/compara_arvores.sh compara os dois.
//!
//! Formato:
//! - cada comando numa linha, com 2 espaços de recuo por nível de bloco;
//! - cada coisa marca onde começa: `nome@linha:coluna`;
//! - expressões ficam entre parênteses: `(+@3:7 (var@3:5 x) (int@3:9 1))`.

use crate::ast::*;

pub fn program(p: &Program) -> String {
    let mut d = Dump { out: String::new() };
    for (name, l, c) in &p.imports {
        d.line(0, &format!("import@{}:{} {}", l, c, name));
    }
    for s in &p.structs {
        d.line(0, &format!("struct@{}:{} {}", s.line, s.col, s.name));
        for (n, t) in &s.fields {
            d.line(1, &format!("{}: {}", n, t));
        }
    }
    for e in &p.enums {
        d.line(0, &format!("enum@{}:{} {}", e.line, e.col, e.name));
        for (v, fields) in &e.variants {
            if fields.is_empty() {
                d.line(1, v);
            } else {
                d.line(1, &format!("{}({})", v, fields_text(fields)));
            }
        }
    }
    for f in &p.fns {
        let params: Vec<String> = f
            .params
            .iter()
            .map(|(n, t)| match t {
                Some(t) => format!("{}: {}", n, t),
                None => n.clone(),
            })
            .collect();
        let ret = match &f.ret {
            Some(t) => format!(" -> {}", t),
            None => String::new(),
        };
        d.line(
            0,
            &format!(
                "func@{}:{} {}({}){}",
                f.line,
                f.col,
                f.name,
                params.join(", "),
                ret
            ),
        );
        d.body(1, &f.body);
    }
    d.line(0, "main");
    d.body(1, &p.main);
    d.out
}

fn fields_text(fields: &[(String, Type)]) -> String {
    let v: Vec<String> = fields
        .iter()
        .map(|(n, t)| format!("{}: {}", n, t))
        .collect();
    v.join(", ")
}

struct Dump {
    out: String,
}

impl Dump {
    fn line(&mut self, depth: usize, text: &str) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn body(&mut self, depth: usize, body: &[Stmt]) {
        for s in body {
            self.stmt(depth, s);
        }
    }

    fn stmt(&mut self, depth: usize, s: &Stmt) {
        let at = format!("@{}:{}", s.line, s.col);
        match &s.kind {
            StmtKind::Assign { name, ty, value } => {
                let t = match ty {
                    Some(t) => format!(": {}", t),
                    None => String::new(),
                };
                self.line(
                    depth,
                    &format!("assign{} {}{} = {}", at, name, t, expr(value)),
                );
            }
            StmtKind::Expr(e) => self.line(depth, &format!("expr{} {}", at, expr(e))),
            StmtKind::IndexAssign {
                target,
                index,
                op,
                value,
            } => self.line(
                depth,
                &format!(
                    "index_assign{} {} {} {}= {}",
                    at,
                    expr(target),
                    expr(index),
                    op.map(binop_text).unwrap_or(""),
                    expr(value)
                ),
            ),
            StmtKind::FieldAssign {
                target,
                field,
                op,
                value,
            } => self.line(
                depth,
                &format!(
                    "field_assign{} {} {} {}= {}",
                    at,
                    expr(target),
                    field,
                    op.map(binop_text).unwrap_or(""),
                    expr(value)
                ),
            ),
            StmtKind::Match { value, cases } => {
                self.line(depth, &format!("match{} {}", at, expr(value)));
                for c in cases {
                    let pats: Vec<String> = c.pats.iter().map(pattern).collect();
                    self.line(
                        depth + 1,
                        &format!("case@{}:{} {}", c.line, c.col, pats.join(" | ")),
                    );
                    self.body(depth + 2, &c.body);
                }
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                for (i, (cond, body)) in branches.iter().enumerate() {
                    if i == 0 {
                        self.line(depth, &format!("if{} {}", at, expr(cond)));
                    } else {
                        self.line(depth, &format!("elif {}", expr(cond)));
                    }
                    self.body(depth + 1, body);
                }
                if let Some(body) = else_body {
                    self.line(depth, "else");
                    self.body(depth + 1, body);
                }
            }
            StmtKind::While { cond, body } => {
                self.line(depth, &format!("while{} {}", at, expr(cond)));
                self.body(depth + 1, body);
            }
            StmtKind::For { var, iter, body } => {
                self.line(depth, &format!("for{} {} {}", at, var, expr(iter)));
                self.body(depth + 1, body);
            }
            StmtKind::Pass => self.line(depth, &format!("pass{}", at)),
            StmtKind::Return(None) => self.line(depth, &format!("return{}", at)),
            StmtKind::Return(Some(e)) => self.line(depth, &format!("return{} {}", at, expr(e))),
            StmtKind::Break => self.line(depth, &format!("break{}", at)),
            StmtKind::Continue => self.line(depth, &format!("continue{}", at)),
        }
    }
}

fn expr(e: &Expr) -> String {
    let at = format!("@{}:{}", e.line, e.col);
    let list =
        |items: &[Expr]| -> String { items.iter().map(|x| format!(" {}", expr(x))).collect() };
    let inner = match &e.kind {
        ExprKind::Int(v) => format!("int{} {}", at, v),
        ExprKind::Float(v) => format!("float{} {}", at, crate::float_repr(*v)),
        ExprKind::Bool(b) => format!("bool{} {}", at, b),
        ExprKind::Str(s) => format!("str{} \"{}\"", at, crate::escape(s)),
        ExprKind::Var(n) => format!("var{} {}", at, n),
        ExprKind::Unary(op, x) => {
            let op = match op {
                UnOp::Neg => "-",
                UnOp::Not => "not",
                UnOp::BitNot => "~",
            };
            format!("{}{} {}", op, at, expr(x))
        }
        ExprKind::Binary(op, a, b) => format!("{}{} {} {}", binop_text(*op), at, expr(a), expr(b)),
        ExprKind::Call(n, args) => format!("call{} {}{}", at, n, list(args)),
        ExprKind::Index(v, i) => format!("index{} {} {}", at, expr(v), expr(i)),
        ExprKind::Slice(v, a, b) => {
            let side = |x: &Option<Box<Expr>>| match x {
                Some(x) => expr(x),
                None => "_".to_string(),
            };
            format!("slice{} {} {} {}", at, expr(v), side(a), side(b))
        }
        ExprKind::List(items) => format!("list{}{}", at, list(items)),
        ExprKind::Method(v, n, args) => format!("method{} {} {}{}", at, expr(v), n, list(args)),
        ExprKind::Field(v, n) => format!("field{} {} {}", at, expr(v), n),
        ExprKind::Dict(pairs) => {
            let mut s = format!("dict{}", at);
            for (k, v) in pairs {
                s.push_str(&format!(" {} {}", expr(k), expr(v)));
            }
            s
        }
    };
    format!("({})", inner)
}

fn pattern(p: &Pattern) -> String {
    match p {
        Pattern::Any => "_".to_string(),
        Pattern::Int(v) => v.to_string(),
        Pattern::Str(s) => format!("\"{}\"", crate::escape(s)),
        Pattern::Bool(b) => b.to_string(),
        Pattern::Variant {
            enum_name,
            variant,
            binds,
        } => {
            if binds.is_empty() {
                format!("{}.{}", enum_name, variant)
            } else {
                format!("{}.{}({})", enum_name, variant, binds.join(", "))
            }
        }
    }
}

fn binop_text(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Pow => "**",
        BinOp::FloorDiv => "//",
        BinOp::FloatDiv => "///",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::In => "in",
        BinOp::NotIn => "not in",
    }
}
