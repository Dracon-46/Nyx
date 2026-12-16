//! Verificador: deduz e confere os tipos de todo o programa.
//!
//! - `x = 3` cria a variável com o tipo do valor (inferência);
//!   `x: f64 = 3.0` usa o tipo declarado.
//! - Tipos de retorno não declarados são deduzidos dos `return` da função,
//!   verificando a função chamada sob demanda.
//! - Resultado: uma tabela com o tipo de cada expressão (pelo id) e a lista de
//!   variáveis de cada função, usada pelo gerador de código.

use std::collections::HashMap;

use crate::ast::*;
use crate::error::CompileError;

pub const MAIN: &str = "__main__";

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Signature {
    pub params: Vec<Type>,
    pub ret: Type,
}

pub struct Checked {
    pub expr_types: Vec<Type>,
    pub sigs: HashMap<String, Signature>,
    /// variáveis de cada função (nome, tipo), na ordem em que aparecem
    pub locals: HashMap<String, Vec<(String, Type)>>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Pending,
    InProgress,
    Done,
}

struct FnCtx {
    vars: HashMap<String, Type>,
    order: Vec<(String, Type)>,
    declared_ret: Option<Type>,
    found_rets: Vec<(Type, usize, usize)>,
    loop_depth: usize,
}

struct Checker<'a> {
    prog: &'a Program,
    index: HashMap<String, usize>,
    state: Vec<State>,
    rets: Vec<Option<Type>>,
    expr_types: Vec<Option<Type>>,
    locals: HashMap<String, Vec<(String, Type)>>,
    ctx: Vec<FnCtx>,
}

const BUILTINS: [&str; 3] = ["print", "int", "float"];

pub fn check(prog: &Program) -> Result<Checked, CompileError> {
    let mut index = HashMap::new();
    for (i, f) in prog.fns.iter().enumerate() {
        if BUILTINS.contains(&f.name.as_str()) {
            return Err(CompileError::new(f.line, f.col, format!("'{}' is a built-in function name", f.name)));
        }
        if index.insert(f.name.clone(), i).is_some() {
            return Err(CompileError::new(f.line, f.col, format!("function '{}' is defined twice", f.name)));
        }
        let mut seen = Vec::new();
        for (p, _) in &f.params {
            if seen.contains(p) {
                return Err(CompileError::new(f.line, f.col, format!("parameter '{}' is repeated", p)));
            }
            seen.push(p.clone());
        }
    }
    let mut c = Checker {
        prog,
        index,
        state: vec![State::Pending; prog.fns.len()],
        rets: prog.fns.iter().map(|f| f.ret).collect(),
        expr_types: vec![None; prog.expr_count],
        locals: HashMap::new(),
        ctx: Vec::new(),
    };
    for i in 0..prog.fns.len() {
        c.check_fn(i)?;
    }
    // programa principal
    c.ctx.push(FnCtx {
        vars: HashMap::new(),
        order: Vec::new(),
        declared_ret: Some(Type::Unit),
        found_rets: Vec::new(),
        loop_depth: 0,
    });
    c.block(&prog.main)?;
    let ctx = c.ctx.pop().unwrap();
    c.locals.insert(MAIN.to_string(), ctx.order);

    let mut sigs = HashMap::new();
    for (i, f) in prog.fns.iter().enumerate() {
        sigs.insert(
            f.name.clone(),
            Signature { params: f.params.iter().map(|p| p.1).collect(), ret: c.rets[i].unwrap() },
        );
    }
    let expr_types = c.expr_types.into_iter().map(|t| t.unwrap_or(Type::Unit)).collect();
    Ok(Checked { expr_types, sigs, locals: c.locals })
}

impl<'a> Checker<'a> {
    fn ctx(&mut self) -> &mut FnCtx {
        self.ctx.last_mut().unwrap()
    }

    /// Verifica a função i e devolve seu tipo de retorno.
    fn check_fn(&mut self, i: usize) -> Result<Type, CompileError> {
        let prog = self.prog;
        let f = &prog.fns[i];
        match self.state[i] {
            State::Done => return Ok(self.rets[i].unwrap()),
            State::InProgress => {
                return match f.ret {
                    Some(t) => Ok(t),
                    None => Err(CompileError::new(
                        f.line,
                        f.col,
                        format!("function '{}' is recursive; declare its return type (e.g. -> int)", f.name),
                    )),
                }
            }
            State::Pending => {}
        }
        self.state[i] = State::InProgress;
        let mut ctx = FnCtx {
            vars: HashMap::new(),
            order: Vec::new(),
            declared_ret: f.ret,
            found_rets: Vec::new(),
            loop_depth: 0,
        };
        for (name, ty) in &f.params {
            ctx.vars.insert(name.clone(), *ty);
            ctx.order.push((name.clone(), *ty));
        }
        self.ctx.push(ctx);
        let result = self.block(&f.body);
        let ctx = self.ctx.pop().unwrap();
        result?;
        let ret = match f.ret {
            Some(t) => t,
            None => {
                let mut ret = Type::Unit;
                for (k, (t, l, c)) in ctx.found_rets.iter().enumerate() {
                    if k == 0 {
                        ret = *t;
                    } else if *t != ret {
                        return Err(CompileError::new(
                            *l,
                            *c,
                            format!("function '{}' returns {} here but {} before", f.name, t, ret),
                        ));
                    }
                }
                ret
            }
        };
        self.rets[i] = Some(ret);
        self.locals.insert(f.name.clone(), ctx.order);
        self.state[i] = State::Done;
        Ok(ret)
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<(), CompileError> {
        for s in stmts {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), CompileError> {
        match &s.kind {
            StmtKind::Assign { name, ty, value } => {
                let vt = self.expr(value)?;
                if vt == Type::Unit {
                    return Err(CompileError::new(value.line, value.col, "this expression has no value"));
                }
                let existing = self.ctx().vars.get(name).copied();
                match (existing, ty) {
                    (Some(old), Some(t)) if old != *t => {
                        return Err(CompileError::new(
                            s.line,
                            s.col,
                            format!("'{}' already has type {}; it cannot become {}", name, old, t),
                        ))
                    }
                    (Some(old), _) => {
                        if vt != old {
                            return Err(CompileError::new(
                                value.line,
                                value.col,
                                format!("'{}' has type {} but this value is {}", name, old, vt),
                            ));
                        }
                    }
                    (None, decl) => {
                        let t = decl.unwrap_or(vt);
                        if vt != t {
                            return Err(CompileError::new(
                                value.line,
                                value.col,
                                format!("'{}' was declared {} but this value is {}", name, t, vt),
                            ));
                        }
                        let ctx = self.ctx();
                        ctx.vars.insert(name.clone(), t);
                        ctx.order.push((name.clone(), t));
                    }
                }
            }
            StmtKind::Expr(e) => {
                self.expr(e)?;
            }
            StmtKind::If { branches, else_body } => {
                for (cond, body) in branches {
                    self.expect_type(cond, Type::Bool, "condition")?;
                    self.block(body)?;
                }
                if let Some(b) = else_body {
                    self.block(b)?;
                }
            }
            StmtKind::While { cond, body } => {
                self.expect_type(cond, Type::Bool, "condition")?;
                self.ctx().loop_depth += 1;
                self.block(body)?;
                self.ctx().loop_depth -= 1;
            }
            StmtKind::Return(value) => {
                let t = match value {
                    Some(e) => self.expr(e)?,
                    None => Type::Unit,
                };
                let ctx = self.ctx();
                if let Some(decl) = ctx.declared_ret {
                    if t != decl {
                        let msg = if decl == Type::Unit && ctx.found_rets.is_empty() && value.is_some() {
                            "the main program cannot return a value".to_string()
                        } else {
                            format!("this function returns {} but this value is {}", decl, t)
                        };
                        return Err(CompileError::new(s.line, s.col, msg));
                    }
                }
                ctx.found_rets.push((t, s.line, s.col));
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.ctx().loop_depth == 0 {
                    return Err(CompileError::new(s.line, s.col, "'break'/'continue' outside of a loop"));
                }
            }
        }
        Ok(())
    }

    fn expect_type(&mut self, e: &Expr, want: Type, what: &str) -> Result<(), CompileError> {
        let t = self.expr(e)?;
        if t != want {
            return Err(CompileError::new(e.line, e.col, format!("{} must be {}, found {}", what, want, t)));
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<Type, CompileError> {
        let t = self.expr_inner(e)?;
        self.expr_types[e.id] = Some(t);
        Ok(t)
    }

    fn expr_inner(&mut self, e: &Expr) -> Result<Type, CompileError> {
        let err = |msg: String| CompileError::new(e.line, e.col, msg);
        Ok(match &e.kind {
            ExprKind::Int(_) => Type::I64,
            ExprKind::Float(_) => Type::F64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Var(name) => match self.ctx().vars.get(name) {
                Some(t) => *t,
                None => return Err(err(format!("variable '{}' is used before it is assigned", name))),
            },
            ExprKind::Unary(op, inner) => {
                let t = self.expr(inner)?;
                match (op, t) {
                    (UnOp::Neg, Type::I64) | (UnOp::Neg, Type::F64) => t,
                    (UnOp::Not, Type::Bool) => Type::Bool,
                    (UnOp::Neg, _) => return Err(err(format!("cannot negate a value of type {}", t))),
                    (UnOp::Not, _) => return Err(err(format!("'not' needs bool, found {}", t))),
                }
            }
            ExprKind::Binary(op, l, r) => {
                let lt = self.expr(l)?;
                let rt = self.expr(r)?;
                use BinOp::*;
                match op {
                    And | Or => {
                        if lt != Type::Bool || rt != Type::Bool {
                            return Err(err(format!("'and'/'or' need bool on both sides, found {} and {}", lt, rt)));
                        }
                        Type::Bool
                    }
                    Add | Sub | Mul | Div | Rem => {
                        if lt != rt || !matches!(lt, Type::I64 | Type::F64) {
                            return Err(err(mismatch(lt, rt, "arithmetic")));
                        }
                        lt
                    }
                    Lt | Le | Gt | Ge => {
                        if lt != rt || !matches!(lt, Type::I64 | Type::F64) {
                            return Err(err(mismatch(lt, rt, "comparison")));
                        }
                        Type::Bool
                    }
                    Eq | Ne => {
                        if lt != rt || !matches!(lt, Type::I64 | Type::F64 | Type::Bool) {
                            return Err(err(mismatch(lt, rt, "comparison")));
                        }
                        Type::Bool
                    }
                }
            }
            ExprKind::Call(name, args) => self.call(e, name, args)?,
        })
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Result<Type, CompileError> {
        let err = |msg: String| CompileError::new(e.line, e.col, msg);
        match name {
            "print" => {
                for a in args {
                    let t = self.expr(a)?;
                    if t == Type::Unit {
                        return Err(CompileError::new(a.line, a.col, "this expression has no value to print"));
                    }
                }
                Ok(Type::Unit)
            }
            "int" | "float" => {
                if args.len() != 1 {
                    return Err(err(format!("'{}' takes exactly 1 argument", name)));
                }
                let t = self.expr(&args[0])?;
                let (from, to) = if name == "int" { (Type::F64, Type::I64) } else { (Type::I64, Type::F64) };
                if t != from {
                    return Err(err(format!("'{}' converts {} to {}; got {}", name, from, to, t)));
                }
                Ok(to)
            }
            _ => {
                let i = match self.index.get(name) {
                    Some(i) => *i,
                    None => return Err(err(format!("unknown function '{}'", name))),
                };
                let prog = self.prog;
                let f = &prog.fns[i];
                if args.len() != f.params.len() {
                    return Err(err(format!(
                        "'{}' takes {} argument(s) but {} were given",
                        name,
                        f.params.len(),
                        args.len()
                    )));
                }
                for (a, (pname, pt)) in args.iter().zip(&f.params) {
                    let t = self.expr(a)?;
                    if t != *pt {
                        return Err(CompileError::new(
                            a.line,
                            a.col,
                            format!("argument '{}' of '{}' must be {}, found {}", pname, name, pt, t),
                        ));
                    }
                }
                self.check_fn(i)
            }
        }
    }
}

fn mismatch(l: Type, r: Type, what: &str) -> String {
    if l != r && matches!(l, Type::I64 | Type::F64) && matches!(r, Type::I64 | Type::F64) {
        format!("{} between {} and {}; convert one side with int() or float()", what, l, r)
    } else {
        format!("{} is not defined for {} and {}", what, l, r)
    }
}
