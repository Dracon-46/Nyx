//! Verificador: deduz e confere os tipos de todo o programa.
//!
//! - `x = 3` cria a variável com o tipo do valor (inferência);
//!   `x: f64 = 3.0` usa o tipo declarado.
//! - Tipos de retorno não declarados são deduzidos dos `return` da função,
//!   verificando a função chamada sob demanda.
//! - Resultado: uma tabela com o tipo de cada expressão (pelo id) e a lista de
//!   variáveis de cada função, usada pelo gerador de código.

//! - Função com parâmetro sem tipo (`func soma(a, b)`) é genérica: para cada
//!   combinação de tipos usada nas chamadas, o verificador cria uma cópia
//!   concreta (`soma<int,int>`, `soma<float,float>`) e verifica essa cópia
//!   (monomorfização, como no Rust e nos templates de C++). Uma função
//!   genérica que nunca é chamada não é verificada.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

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
    /// Funções concretas, que o gerador transforma em código: as que têm
    /// todos os tipos escritos e as cópias das genéricas (`soma<int,int>`).
    pub fns: Vec<FnDef>,
    /// Para cada chamada a uma função do usuário (pelo id da expressão), o
    /// nome da função concreta chamada: "dobro" ou "soma<int,int>".
    pub call_targets: HashMap<usize, String>,
    /// As structs do programa, na ordem em que foram escritas.
    pub structs: Vec<StructDef>,
    pub enums: Vec<EnumDef>,
    /// Expressões que criam uma variante (`Token.Mais`, `Token.Numero(3)`),
    /// pelo id: (nome do enum, posição da variante).
    pub variants: HashMap<usize, (String, usize)>,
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
    /// Variáveis que com certeza já receberam valor neste ponto, por
    /// qualquer caminho que o programa tenha feito até aqui.
    assigned: HashSet<String>,
    /// Este ponto nunca é alcançado (veio depois de return, break,
    /// continue ou exit). Aqui não há o que conferir sobre valores.
    dead: bool,
}

struct Checker<'a> {
    prog: &'a Program,
    /// nome escrito no programa -> posição em prog.fns
    index: HashMap<String, usize>,
    /// funções concretas; state e rets andam junto (mesma posição)
    fns: Vec<Rc<FnDef>>,
    /// nome concreto ("soma<int,int>") -> posição em fns
    by_name: HashMap<String, usize>,
    state: Vec<State>,
    rets: Vec<Option<Type>>,
    expr_types: Vec<Option<Type>>,
    /// próximo id livre para as expressões das cópias
    next_id: usize,
    locals: HashMap<String, Vec<(String, Type)>>,
    call_targets: HashMap<usize, String>,
    ctx: Vec<FnCtx>,
    /// nome da struct -> posição em prog.structs
    structs: HashMap<String, usize>,
    /// nome do enum -> posição em prog.enums
    enums: HashMap<String, usize>,
    variants: HashMap<usize, (String, usize)>,
}

fn is_generic(f: &FnDef) -> bool {
    f.params.iter().any(|(_, t)| t.is_none())
}

const BUILTINS: [&str; 15] = [
    "print",
    "int",
    "float",
    "len",
    "str",
    "ord",
    "chr",
    "read_file",
    "write_file",
    "args",
    "exit",
    "run",
    "range",
    "byte",
    "sqrt",
];

/// Nomes que uma struct não pode ter: os tipos que já existem.
const TYPE_NAMES: [&str; 6] = ["int", "float", "bool", "str", "list", "dict"];

pub fn check(prog: &Program) -> Result<Checked, CompileError> {
    let mut structs = HashMap::new();
    let mut enums = HashMap::new();
    // nomes de tipos já definidos, para achar repetidos
    let mut type_names = HashSet::new();
    for (i, s) in prog.structs.iter().enumerate() {
        new_type(&mut type_names, &s.name, s.line, s.col)?;
        structs.insert(s.name.clone(), i);
        no_repeats(
            s.fields.iter().map(|f| &f.0),
            "campo",
            &s.name,
            s.line,
            s.col,
        )?;
    }
    for (i, en) in prog.enums.iter().enumerate() {
        new_type(&mut type_names, &en.name, en.line, en.col)?;
        enums.insert(en.name.clone(), i);
        no_repeats(
            en.variants.iter().map(|v| &v.0),
            "variante",
            &en.name,
            en.line,
            en.col,
        )?;
        for (v, fields) in &en.variants {
            let owner = format!("{}.{}", en.name, v);
            no_repeats(
                fields.iter().map(|f| &f.0),
                "campo",
                &owner,
                en.line,
                en.col,
            )?;
        }
    }
    let types = Types {
        structs: &structs,
        enums: &enums,
    };
    // Todo tipo escrito precisa existir: campos, parâmetros e retornos.
    for s in &prog.structs {
        for (_, t) in &s.fields {
            types.known(t, s.line, s.col)?;
        }
    }
    for en in &prog.enums {
        for (_, t) in en.variants.iter().flat_map(|v| &v.1) {
            types.known(t, en.line, en.col)?;
        }
    }
    for f in &prog.fns {
        for t in f.params.iter().filter_map(|p| p.1.as_ref()).chain(&f.ret) {
            types.known(t, f.line, f.col)?;
        }
        if type_names.contains(&f.name) {
            return Err(CompileError::new(
                f.line,
                f.col,
                format!("já existe um tipo chamado '{}'", f.name),
            ));
        }
    }
    let mut index = HashMap::new();
    for (i, f) in prog.fns.iter().enumerate() {
        if BUILTINS.contains(&f.name.as_str()) {
            return Err(CompileError::new(
                f.line,
                f.col,
                format!("'{}' é o nome de uma função embutida", f.name),
            ));
        }
        if index.insert(f.name.clone(), i).is_some() {
            return Err(CompileError::new(
                f.line,
                f.col,
                format!("a função '{}' foi definida duas vezes", f.name),
            ));
        }
        let mut seen = Vec::new();
        for (p, _) in &f.params {
            if seen.contains(p) {
                return Err(CompileError::new(
                    f.line,
                    f.col,
                    format!("o parâmetro '{}' aparece repetido", p),
                ));
            }
            seen.push(p.clone());
        }
    }
    let mut c = Checker {
        prog,
        index,
        fns: Vec::new(),
        by_name: HashMap::new(),
        state: Vec::new(),
        rets: Vec::new(),
        expr_types: vec![None; prog.expr_count],
        next_id: prog.expr_count,
        locals: HashMap::new(),
        call_targets: HashMap::new(),
        ctx: Vec::new(),
        structs,
        enums,
        variants: HashMap::new(),
    };
    // Funções com todos os tipos escritos são verificadas mesmo que ninguém
    // as chame. As genéricas só viram cópias quando são chamadas.
    for f in &prog.fns {
        if !is_generic(f) {
            c.add_concrete(f.clone());
        }
    }
    for i in 0..c.fns.len() {
        c.check_fn(i)?;
    }
    // programa principal
    c.ctx.push(FnCtx {
        vars: HashMap::new(),
        order: Vec::new(),
        declared_ret: Some(Type::Unit),
        found_rets: Vec::new(),
        loop_depth: 0,
        assigned: HashSet::new(),
        dead: false,
    });
    c.block(&prog.main)?;
    let ctx = c.ctx.pop().unwrap();
    c.locals.insert(MAIN.to_string(), ctx.order);

    let mut sigs = HashMap::new();
    for (i, f) in c.fns.iter().enumerate() {
        sigs.insert(
            f.name.clone(),
            Signature {
                params: f.params.iter().map(|p| concrete(&p.1)).collect(),
                ret: c.rets[i].clone().unwrap(),
            },
        );
    }
    let fns = c
        .fns
        .into_iter()
        .map(|f| Rc::try_unwrap(f).unwrap_or_else(|rc| (*rc).clone()))
        .collect();
    let expr_types = c
        .expr_types
        .into_iter()
        .map(|t| t.unwrap_or(Type::Unit))
        .collect();
    Ok(Checked {
        expr_types,
        sigs,
        locals: c.locals,
        fns,
        call_targets: c.call_targets,
        structs: prog.structs.clone(),
        enums: prog.enums.clone(),
        variants: c.variants,
    })
}

/// Registra o nome de um tipo novo (struct ou enum), com erro se ele já
/// existe ou é um nome da linguagem.
fn new_type(
    names: &mut HashSet<String>,
    name: &str,
    line: usize,
    col: usize,
) -> Result<(), CompileError> {
    let err = |msg: String| Err(CompileError::new(line, col, msg));
    if TYPE_NAMES.contains(&name) || BUILTINS.contains(&name) {
        return err(format!("'{}' já é um nome da linguagem", name));
    }
    if !names.insert(name.to_string()) {
        return err(format!("o tipo '{}' foi definido duas vezes", name));
    }
    Ok(())
}

/// Erro se algum nome aparece duas vezes (campos de uma struct, variantes...).
fn no_repeats<'n>(
    names: impl Iterator<Item = &'n String>,
    what: &str,
    owner: &str,
    line: usize,
    col: usize,
) -> Result<(), CompileError> {
    let mut seen = HashSet::new();
    for n in names {
        if !seen.insert(n) {
            return Err(CompileError::new(
                line,
                col,
                format!("o {} '{}' aparece repetido em '{}'", what, n, owner),
            ));
        }
    }
    Ok(())
}

/// Os tipos com nome do programa: structs e enums.
struct Types<'t> {
    structs: &'t HashMap<String, usize>,
    enums: &'t HashMap<String, usize>,
}

impl Types<'_> {
    /// Confere se o tipo escrito existe.
    fn known(&self, t: &Type, line: usize, col: usize) -> Result<(), CompileError> {
        match t {
            Type::List(e) => self.known(e, line, col),
            Type::Dict(k, v) => {
                if !matches!(**k, Type::I64 | Type::Str) {
                    return Err(CompileError::new(
                        line,
                        col,
                        format!(
                            "as chaves de um dicionário precisam ser int ou str, não {}",
                            k
                        ),
                    ));
                }
                self.known(v, line, col)
            }
            Type::Named(name)
                if !self.structs.contains_key(name) && !self.enums.contains_key(name) =>
            {
                Err(CompileError::new(
                    line,
                    col,
                    format!("tipo desconhecido '{}'", name),
                ))
            }
            _ => Ok(()),
        }
    }
}

/// O corpo tem algum `return valor`? Sem nenhum, a função não devolve nada,
/// e isso já se sabe antes de verificar o corpo (serve para as recursivas).
fn returns_value(body: &[Stmt]) -> bool {
    body.iter().any(|s| match &s.kind {
        StmtKind::Return(v) => v.is_some(),
        StmtKind::If {
            branches,
            else_body,
        } => {
            branches.iter().any(|(_, b)| returns_value(b))
                || else_body.as_deref().is_some_and(returns_value)
        }
        StmtKind::While { body, .. } | StmtKind::For { body, .. } => returns_value(body),
        StmtKind::Match { cases, .. } => cases.iter().any(|c| returns_value(&c.body)),
        _ => false,
    })
}

/// O corpo tem um `break` deste laço? Os `break` de laços de dentro não contam.
fn has_break(body: &[Stmt]) -> bool {
    body.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::If {
            branches,
            else_body,
        } => {
            branches.iter().any(|(_, b)| has_break(b))
                || else_body.as_deref().is_some_and(has_break)
        }
        StmtKind::Match { cases, .. } => cases.iter().any(|c| has_break(&c.body)),
        _ => false,
    })
}

/// Tipo de um parâmetro de função concreta (sempre existe nelas).
fn concrete(t: &Option<Type>) -> Type {
    t.clone()
        .expect("função concreta tem todos os parâmetros com tipo")
}

impl<'a> Checker<'a> {
    fn ctx(&mut self) -> &mut FnCtx {
        self.ctx.last_mut().unwrap()
    }

    /// Registra uma função concreta e devolve sua posição em `fns`.
    fn add_concrete(&mut self, f: FnDef) -> usize {
        let i = self.fns.len();
        self.by_name.insert(f.name.clone(), i);
        self.state.push(State::Pending);
        self.rets.push(f.ret.clone());
        self.fns.push(Rc::new(f));
        i
    }

    /// Cópia concreta da função genérica `f` para os tipos `types`.
    /// Cria a cópia na primeira vez; depois, reaproveita.
    fn instance(&mut self, f: &FnDef, types: &[Type]) -> usize {
        let names: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        let name = format!("{}<{}>", f.name, names.join(","));
        if let Some(&i) = self.by_name.get(&name) {
            return i;
        }
        let mut copy = f.clone();
        copy.name = name;
        for (param, t) in copy.params.iter_mut().zip(types) {
            param.1 = Some(t.clone());
        }
        // Ids novos: cada cópia guarda os tipos das suas expressões em
        // posições próprias da tabela (a + b é int numa cópia e float em outra).
        renumber_block(&mut copy.body, &mut self.next_id);
        self.expr_types.resize(self.next_id, None);
        self.add_concrete(copy)
    }

    /// Verifica a função concreta i e devolve seu tipo de retorno.
    fn check_fn(&mut self, i: usize) -> Result<Type, CompileError> {
        let f = Rc::clone(&self.fns[i]);
        match self.state[i] {
            State::Done => return Ok(self.rets[i].clone().unwrap()),
            State::InProgress => {
                return match &f.ret {
                    Some(t) => Ok(t.clone()),
                    // Sem `->` e sem `return valor` no corpo: não devolve nada.
                    None if !returns_value(&f.body) => Ok(Type::Unit),
                    None => Err(CompileError::new(
                        f.line,
                        f.col,
                        format!(
                            "a função '{}' é recursiva; declare o tipo de retorno (ex.: -> int)",
                            f.name
                        ),
                    )),
                };
            }
            State::Pending => {}
        }
        self.state[i] = State::InProgress;
        let mut ctx = FnCtx {
            vars: HashMap::new(),
            order: Vec::new(),
            declared_ret: f.ret.clone(),
            found_rets: Vec::new(),
            loop_depth: 0,
            assigned: HashSet::new(),
            dead: false,
        };
        for (name, ty) in &f.params {
            ctx.assigned.insert(name.clone());
            ctx.vars.insert(name.clone(), concrete(ty));
            ctx.order.push((name.clone(), concrete(ty)));
        }
        self.ctx.push(ctx);
        let result = self.block(&f.body);
        let ctx = self.ctx.pop().unwrap();
        result?;
        let reaches_end = !ctx.dead;
        let ret = match &f.ret {
            Some(t) => t.clone(),
            None => {
                let mut ret = Type::Unit;
                for (k, (t, l, c)) in ctx.found_rets.iter().enumerate() {
                    if k == 0 {
                        ret = t.clone();
                    } else if *t != ret {
                        return Err(CompileError::new(
                            *l,
                            *c,
                            format!(
                                "a função '{}' devolve {} aqui, mas devolveu {} antes",
                                f.name, t, ret
                            ),
                        ));
                    }
                }
                ret
            }
        };
        // Chegar ao fim sem return devolveria um valor zerado (para structs,
        // listas e dicionários, um endereço nulo): isso não é permitido.
        if reaches_end && ret != Type::Unit {
            return Err(CompileError::new(
                f.line,
                f.col,
                format!(
                    "a função '{}' devolve {}, mas pode chegar ao fim sem return",
                    f.name, ret
                ),
            ));
        }
        self.rets[i] = Some(ret.clone());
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
                if let Some(t) = ty {
                    let types = Types {
                        structs: &self.structs,
                        enums: &self.enums,
                    };
                    types.known(t, s.line, s.col)?;
                }
                let existing = self.ctx().vars.get(name).cloned();
                // [] sozinho não diz o tipo: vem do declarado ou da variável
                let hint = ty.clone().or(existing.clone());
                let vt = self.expr_with(value, hint.as_ref())?;
                if vt == Type::Unit {
                    return Err(CompileError::new(
                        value.line,
                        value.col,
                        "esta expressão não tem valor",
                    ));
                }
                match (existing, ty) {
                    (Some(old), Some(t)) if old != *t => {
                        return Err(CompileError::new(
                            s.line,
                            s.col,
                            format!("'{}' já tem o tipo {}; não pode virar {}", name, old, t),
                        ));
                    }
                    (Some(old), _) => {
                        if vt != old {
                            return Err(CompileError::new(
                                value.line,
                                value.col,
                                format!("'{}' tem o tipo {}, mas este valor é {}", name, old, vt),
                            ));
                        }
                    }
                    (None, decl) => {
                        let t = decl.clone().unwrap_or(vt.clone());
                        if vt != t {
                            return Err(CompileError::new(
                                value.line,
                                value.col,
                                format!(
                                    "'{}' foi declarada como {}, mas este valor é {}",
                                    name, t, vt
                                ),
                            ));
                        }
                        let ctx = self.ctx();
                        ctx.vars.insert(name.clone(), t.clone());
                        ctx.order.push((name.clone(), t));
                    }
                }
                self.ctx().assigned.insert(name.clone());
            }
            StmtKind::Expr(e) => {
                self.expr(e)?;
                // exit(...) encerra o programa: o que vem depois não roda
                if matches!(&e.kind, ExprKind::Call(n, _) if n == "exit") {
                    self.ctx().dead = true;
                }
            }
            StmtKind::IndexAssign {
                target,
                index,
                op,
                value,
            } => self.index_assign(target, index, *op, value)?,
            StmtKind::FieldAssign {
                target,
                field,
                op,
                value,
            } => {
                let t = self.field_type(target, field, s.line, s.col)?;
                let what = format!("o campo '{}' é {}", field, t);
                self.assign_value(&t, &what, *op, value)?;
            }
            StmtKind::Match { value, cases } => self.match_stmt(value, cases)?,
            StmtKind::If {
                branches,
                else_body,
            } => {
                let entry = self.flow_entry();
                let mut outs = Vec::new();
                for (cond, body) in branches {
                    self.expect_type(cond, Type::Bool, "a condição")?;
                    self.flow_branch(&entry, body, &mut outs)?;
                }
                match else_body {
                    Some(b) => self.flow_branch(&entry, b, &mut outs)?,
                    // sem else, um caminho passa direto, sem entrar em nenhum ramo
                    None => outs.push(entry.0.clone()),
                }
                self.flow_merge(entry, outs);
            }
            StmtKind::While { cond, body } => {
                self.expect_type(cond, Type::Bool, "a condição")?;
                // O corpo pode rodar 0 vezes: o que ele atribui não conta depois.
                let entry = self.flow_entry();
                self.ctx().loop_depth += 1;
                self.flow_branch(&entry, body, &mut Vec::new())?;
                self.ctx().loop_depth -= 1;
                let ctx = self.ctx();
                ctx.assigned = entry.0;
                // `while true` sem break só sai com return ou exit: o que vem
                // depois dele não roda.
                let forever = matches!(cond.kind, ExprKind::Bool(true)) && !has_break(body);
                ctx.dead = entry.1 || forever;
            }
            StmtKind::For { var, iter, body } => {
                let elem = self.for_item(iter)?;
                // Como no while, o corpo pode rodar 0 vezes; dentro dele, a
                // variável do for tem valor.
                let entry = self.flow_entry();
                let ctx = self.ctx();
                ctx.assigned = entry.0.clone();
                ctx.dead = false;
                self.declare(var, &elem, s.line, s.col)?;
                self.ctx().loop_depth += 1;
                self.block(body)?;
                self.ctx().loop_depth -= 1;
                let ctx = self.ctx();
                ctx.assigned = entry.0;
                ctx.dead = entry.1;
            }
            StmtKind::Pass => {}
            StmtKind::Return(value) => {
                let hint = self.ctx().declared_ret.clone();
                let t = match value {
                    Some(e) => self.expr_with(e, hint.as_ref())?,
                    None => Type::Unit,
                };
                let ctx = self.ctx();
                if let Some(decl) = &ctx.declared_ret
                    && t != *decl
                {
                    let msg = if *decl == Type::Unit && ctx.found_rets.is_empty() && value.is_some()
                    {
                        "o programa principal não pode devolver um valor".to_string()
                    } else {
                        format!("esta função devolve {}, mas este valor é {}", decl, t)
                    };
                    return Err(CompileError::new(s.line, s.col, msg));
                }
                ctx.found_rets.push((t, s.line, s.col));
                ctx.dead = true;
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.ctx().loop_depth == 0 {
                    return Err(CompileError::new(
                        s.line,
                        s.col,
                        "'break'/'continue' fora de um laço",
                    ));
                }
                self.ctx().dead = true;
            }
        }
        Ok(())
    }

    /// Tipo da variável de `for x in iter`.
    fn for_item(&mut self, iter: &Expr) -> Result<Type, CompileError> {
        if let ExprKind::Call(name, args) = &iter.kind
            && name == "range"
        {
            if args.is_empty() || args.len() > 3 {
                return Err(CompileError::new(
                    iter.line,
                    iter.col,
                    format!(
                        "range recebe 1 a 3 números (fim; início, fim; início, fim, passo), mas recebeu {}",
                        args.len()
                    ),
                ));
            }
            for a in args {
                self.expect_type(a, Type::I64, "cada número do range")?;
            }
            return Ok(Type::I64);
        }
        let t = self.expr(iter)?;
        match t {
            Type::List(e) => Ok(*e),
            Type::Str => Ok(Type::Str),
            Type::Dict(k, _) => Ok(*k),
            _ => Err(CompileError::new(
                iter.line,
                iter.col,
                format!(
                    "for funciona com listas, textos, dicionários e range(); não com {}",
                    t
                ),
            )),
        }
    }

    /// Estado no começo de um if, while ou match: quem já tem valor, e se
    /// este ponto já era inalcançável.
    fn flow_entry(&mut self) -> (HashSet<String>, bool) {
        let ctx = self.ctx();
        (ctx.assigned.clone(), ctx.dead)
    }

    /// Verifica um ramo começando do estado de entrada. Se o ramo chega ao
    /// fim (não sai com return, break...), guarda quem tem valor no fim dele.
    fn flow_branch(
        &mut self,
        entry: &(HashSet<String>, bool),
        body: &[Stmt],
        outs: &mut Vec<HashSet<String>>,
    ) -> Result<(), CompileError> {
        let ctx = self.ctx();
        ctx.assigned = entry.0.clone();
        ctx.dead = false;
        self.block(body)?;
        let ctx = self.ctx();
        if !ctx.dead {
            outs.push(ctx.assigned.clone());
        }
        Ok(())
    }

    /// Depois dos ramos: com certeza tem valor quem tem valor no fim de
    /// todos os ramos que continuam. Se nenhum continua, o que vem depois
    /// é inalcançável.
    fn flow_merge(&mut self, entry: (HashSet<String>, bool), outs: Vec<HashSet<String>>) {
        let ctx = self.ctx();
        let mut outs = outs.into_iter();
        match outs.next() {
            None => {
                ctx.assigned = entry.0;
                ctx.dead = true;
            }
            Some(first) => {
                ctx.assigned = outs.fold(first, |acc, o| &acc & &o);
                ctx.dead = entry.1;
            }
        }
    }

    fn expect_type(&mut self, e: &Expr, want: Type, what: &str) -> Result<(), CompileError> {
        let t = self.expr(e)?;
        if t != want {
            return Err(CompileError::new(
                e.line,
                e.col,
                format!("{} precisa ser {}, mas é {}", what, want, t),
            ));
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<Type, CompileError> {
        self.expr_with(e, None)
    }

    /// Como `expr`, com uma dica: o tipo que o lugar espera. Só serve para
    /// `[]`, que sozinho não diz de que é a lista (`nomes: list[str] = []`).
    /// Quem usa a dica ainda confere o tipo depois, como sempre.
    fn expr_with(&mut self, e: &Expr, hint: Option<&Type>) -> Result<Type, CompileError> {
        let t = self.expr_inner(e, hint)?;
        self.expr_types[e.id] = Some(t.clone());
        Ok(t)
    }

    fn expr_inner(&mut self, e: &Expr, hint: Option<&Type>) -> Result<Type, CompileError> {
        let err = |msg: String| CompileError::new(e.line, e.col, msg);
        Ok(match &e.kind {
            ExprKind::Int(_) => Type::I64,
            ExprKind::Float(_) => Type::F64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Var(name) => match self.ctx.last().unwrap().vars.get(name) {
                Some(_)
                    if !self.ctx.last().unwrap().dead
                        && !self.ctx.last().unwrap().assigned.contains(name) =>
                {
                    return Err(err(format!(
                        "a variável '{}' pode não ter recebido valor aqui: ela só recebe valor \
                         em alguns caminhos (dentro de um if, while, for ou match)",
                        name
                    )));
                }
                Some(t) => t.clone(),
                None => {
                    return Err(err(format!(
                        "a variável '{}' é usada antes de receber um valor",
                        name
                    )));
                }
            },
            ExprKind::Unary(op, inner) => {
                let t = self.expr(inner)?;
                match (op, &t) {
                    (UnOp::Neg, Type::I64) | (UnOp::Neg, Type::F64) => t,
                    (UnOp::Not, Type::Bool) => Type::Bool,
                    (UnOp::BitNot, Type::I64) => Type::I64,
                    (UnOp::BitNot, _) => {
                        return Err(err(format!("'~' só funciona com int, mas recebeu {}", t)));
                    }
                    (UnOp::Neg, _) => {
                        return Err(err(format!(
                            "não dá para inverter o sinal de um valor do tipo {}",
                            t
                        )));
                    }
                    (UnOp::Not, _) => {
                        return Err(err(format!("'not' precisa de bool, mas recebeu {}", t)));
                    }
                }
            }
            ExprKind::Binary(op, l, r) => {
                let lt = self.expr(l)?;
                let rt = self.expr(r)?;
                binary_type(*op, lt, rt).map_err(err)?
            }
            ExprKind::Call(name, args) => self.call(e, name, args)?,
            ExprKind::Index(value, index) => {
                let vt = self.expr(value)?;
                if let Type::Dict(k, v) = vt {
                    self.dict_key(index, &k)?;
                    return Ok(*v);
                }
                self.expect_type(index, Type::I64, "o índice")?;
                match vt {
                    Type::Str => Type::Str,
                    Type::List(elem) => *elem,
                    _ => {
                        return Err(CompileError::new(
                            value.line,
                            value.col,
                            format!(
                                "só dá para usar [ ] em textos, listas e dicionários, não em {}",
                                vt
                            ),
                        ));
                    }
                }
            }
            ExprKind::Dict(pairs) => self.dict(e, pairs, hint)?,
            ExprKind::Slice(value, start, end) => {
                let vt = self.expr(value)?;
                if vt != Type::Str {
                    return Err(CompileError::new(
                        value.line,
                        value.col,
                        format!("pedaços (a[1:3]) só funcionam com textos, não com {}", vt),
                    ));
                }
                for side in [start, end].into_iter().flatten() {
                    self.expect_type(side, Type::I64, "o limite do pedaço")?;
                }
                Type::Str
            }
            ExprKind::List(items) => self.list(e, items, hint)?,
            // Token.Mais e Token.Numero(3): o nome antes do ponto é um enum
            ExprKind::Field(obj, v) if self.enum_name(obj).is_some() => {
                self.variant(e, obj, v, None)?
            }
            ExprKind::Method(obj, v, args) if self.enum_name(obj).is_some() => {
                self.variant(e, obj, v, Some(args))?
            }
            ExprKind::Method(obj, name, args) => self.method(e, obj, name, args)?,
            ExprKind::Field(obj, field) => self.field_type(obj, field, e.line, e.col)?,
        })
    }

    /// Lista literal: todos os itens com o mesmo tipo. `[]` pega o tipo da dica.
    fn list(
        &mut self,
        e: &Expr,
        items: &[Expr],
        hint: Option<&Type>,
    ) -> Result<Type, CompileError> {
        let elem_hint = hint.and_then(|t| t.elem());
        let Some(first) = items.first() else {
            return match hint {
                Some(t @ Type::List(_)) => Ok(t.clone()),
                _ => Err(CompileError::new(
                    e.line,
                    e.col,
                    "lista vazia precisa de tipo: escreva, por exemplo, nomes: list[str] = []",
                )),
            };
        };
        let elem = self.expr_with(first, elem_hint)?;
        for item in items {
            let t = if std::ptr::eq(item, first) {
                elem.clone()
            } else {
                self.expr_with(item, Some(&elem))?
            };
            if t == Type::Unit {
                return Err(CompileError::new(
                    item.line,
                    item.col,
                    "esta expressão não tem valor",
                ));
            }
            if t != elem {
                return Err(CompileError::new(
                    item.line,
                    item.col,
                    format!("a lista começou com {}, mas este item é {}", elem, t),
                ));
            }
        }
        Ok(Type::list_of(elem))
    }

    /// valor.metodo(argumentos)
    fn method(
        &mut self,
        e: &Expr,
        obj: &Expr,
        name: &str,
        args: &[Expr],
    ) -> Result<Type, CompileError> {
        let err = |msg: String| CompileError::new(e.line, e.col, msg);
        let t = self.expr(obj)?;
        if let Type::Dict(k, v) = &t {
            return self.dict_method(e, k, v, name, args);
        }
        let elem = match (&t, name) {
            (Type::List(elem), "append" | "pop") => (**elem).clone(),
            _ => return Err(err(format!("o tipo {} não tem o método '{}'", t, name))),
        };
        let want = if name == "append" { 1 } else { 0 };
        if args.len() != want {
            return Err(err(format!(
                "'{}' recebe {} argumento(s), mas recebeu {}",
                name,
                want,
                args.len()
            )));
        }
        if name == "pop" {
            return Ok(elem);
        }
        // append
        let a = &args[0];
        let at = self.expr_with(a, Some(&elem))?;
        if at != elem {
            return Err(CompileError::new(
                a.line,
                a.col,
                format!("a lista é {}, mas este valor é {}", t, at),
            ));
        }
        Ok(Type::Unit)
    }

    /// lista[i] = valor e lista[i] += valor
    fn index_assign(
        &mut self,
        target: &Expr,
        index: &Expr,
        op: Option<BinOp>,
        value: &Expr,
    ) -> Result<(), CompileError> {
        let tt = self.expr(target)?;
        if let Type::Dict(k, v) = &tt {
            self.dict_key(index, k)?;
            return self.assign_value(v, &format!("o dicionário é {}", tt), op, value);
        }
        let elem = match &tt {
            Type::List(elem) => (**elem).clone(),
            Type::Str => {
                return Err(CompileError::new(
                    target.line,
                    target.col,
                    "textos não podem ser alterados; monte um texto novo, ex.: t = \"x\" + t[1:]",
                ));
            }
            _ => {
                return Err(CompileError::new(
                    target.line,
                    target.col,
                    format!("só dá para alterar um item de uma lista, não de {}", tt),
                ));
            }
        };
        self.expect_type(index, Type::I64, "o índice")?;
        self.assign_value(&elem, &format!("a lista é {}", tt), op, value)
    }

    /// A chave usada em d[chave] precisa ter o tipo das chaves do dicionário.
    fn dict_key(&mut self, key: &Expr, k: &Type) -> Result<(), CompileError> {
        let t = self.expr_with(key, Some(k))?;
        if t != *k {
            return Err(CompileError::new(
                key.line,
                key.col,
                format!("as chaves deste dicionário são {}, mas esta é {}", k, t),
            ));
        }
        Ok(())
    }

    /// {chave: valor, ...}: todas as chaves de um tipo e todos os valores de
    /// um tipo. `{}` pega os tipos da dica.
    fn dict(
        &mut self,
        e: &Expr,
        pairs: &[(Expr, Expr)],
        hint: Option<&Type>,
    ) -> Result<Type, CompileError> {
        let (kh, vh) = match hint {
            Some(Type::Dict(k, v)) => (Some(&**k), Some(&**v)),
            _ => (None, None),
        };
        let Some((k0, v0)) = pairs.first() else {
            return match hint {
                Some(t @ Type::Dict(..)) => Ok(t.clone()),
                _ => Err(CompileError::new(
                    e.line,
                    e.col,
                    "dicionário vazio precisa de tipo: escreva, por exemplo, d: dict[str, int] = {}",
                )),
            };
        };
        let kt = self.expr_with(k0, kh)?;
        let vt = self.expr_with(v0, vh)?;
        let t = Type::Dict(Box::new(kt.clone()), Box::new(vt.clone()));
        Types {
            structs: &self.structs,
            enums: &self.enums,
        }
        .known(&t, k0.line, k0.col)?;
        for (k, v) in &pairs[1..] {
            for (x, want, what) in [(k, &kt, "chave"), (v, &vt, "valor")] {
                let xt = self.expr_with(x, Some(want))?;
                if xt != *want {
                    return Err(CompileError::new(
                        x.line,
                        x.col,
                        format!(
                            "o dicionário começou com {} {}, mas este é {}",
                            what, want, xt
                        ),
                    ));
                }
            }
        }
        Ok(t)
    }

    /// d.get(chave, padrão), d.keys(), d.values()
    fn dict_method(
        &mut self,
        e: &Expr,
        k: &Type,
        v: &Type,
        name: &str,
        args: &[Expr],
    ) -> Result<Type, CompileError> {
        let err = |msg: String| Err(CompileError::new(e.line, e.col, msg));
        let want = match name {
            "get" => 2,
            "keys" | "values" => 0,
            _ => {
                return err(format!(
                    "o tipo dict[{}, {}] não tem o método '{}'",
                    k, v, name
                ));
            }
        };
        if args.len() != want {
            return err(format!(
                "'{}' recebe {} argumento(s), mas recebeu {}",
                name,
                want,
                args.len()
            ));
        }
        match name {
            "keys" => Ok(Type::list_of(k.clone())),
            "values" => Ok(Type::list_of(v.clone())),
            _ => {
                self.dict_key(&args[0], k)?;
                let dt = self.expr_with(&args[1], Some(v))?;
                if dt != *v {
                    return Err(CompileError::new(
                        args[1].line,
                        args[1].col,
                        format!("o valor padrão precisa ser {}, mas é {}", v, dt),
                    ));
                }
                Ok(v.clone())
            }
        }
    }

    /// O valor guardado num lugar do tipo `want` (item de lista ou campo).
    /// `what` começa a mensagem de erro: "a lista é list[int]".
    fn assign_value(
        &mut self,
        want: &Type,
        what: &str,
        op: Option<BinOp>,
        value: &Expr,
    ) -> Result<(), CompileError> {
        let vt = self.expr_with(value, Some(want))?;
        // l[i] += v vale o mesmo que l[i] = l[i] + v
        let result = match op {
            Some(op) => binary_type(op, want.clone(), vt)
                .map_err(|m| CompileError::new(value.line, value.col, m))?,
            None => vt,
        };
        if result != *want {
            return Err(CompileError::new(
                value.line,
                value.col,
                format!("{}, mas este valor é {}", what, result),
            ));
        }
        Ok(())
    }

    /// Tipo de `valor.campo`.
    fn field_type(
        &mut self,
        obj: &Expr,
        field: &str,
        line: usize,
        col: usize,
    ) -> Result<Type, CompileError> {
        let t = self.expr(obj)?;
        let err = |msg: String| Err(CompileError::new(line, col, msg));
        let Type::Named(name) = &t else {
            return err(format!("o tipo {} não tem campos", t));
        };
        if self.enums.contains_key(name) {
            return err(format!(
                "os campos de um enum ({}) só são lidos com match",
                name
            ));
        }
        let def = &self.prog.structs[self.structs[name]];
        match def.fields.iter().find(|(f, _)| f == field) {
            Some((_, ft)) => Ok(ft.clone()),
            None => err(format!("'{}' não tem o campo '{}'", name, field)),
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Result<Type, CompileError> {
        let err = |msg: String| CompileError::new(e.line, e.col, msg);
        match name {
            "print" => {
                for a in args {
                    let t = self.expr(a)?;
                    if t == Type::Unit {
                        return Err(CompileError::new(
                            a.line,
                            a.col,
                            "esta expressão não tem valor para imprimir",
                        ));
                    }
                }
                Ok(Type::Unit)
            }
            // (tipos dos argumentos, tipo do resultado)
            "range" => Err(err(
                "range() só pode ser usado em um for: for i in range(10):".to_string(),
            )),
            "read_file" | "write_file" | "args" | "exit" | "run" | "byte" => {
                let (params, ret): (&[Type], Type) = match name {
                    "byte" => (&[Type::Str, Type::I64], Type::I64),
                    "read_file" => (&[Type::Str], Type::Str),
                    "write_file" => (&[Type::Str, Type::Str], Type::Unit),
                    "args" => (&[], Type::list_of(Type::Str)),
                    "exit" => (&[Type::I64], Type::Unit),
                    _ => (&[Type::Str], Type::I64), // run
                };
                if args.len() != params.len() {
                    return Err(err(format!(
                        "'{}' recebe {} argumento(s), mas recebeu {}",
                        name,
                        params.len(),
                        args.len()
                    )));
                }
                for (a, want) in args.iter().zip(params) {
                    let t = self.expr(a)?;
                    if t != *want {
                        return Err(CompileError::new(
                            a.line,
                            a.col,
                            format!("'{}' precisa de {} aqui, mas recebeu {}", name, want, t),
                        ));
                    }
                }
                Ok(ret)
            }
            "int" | "float" | "len" | "str" | "ord" | "chr" | "sqrt" => {
                if args.len() != 1 {
                    return Err(err(format!("'{}' recebe exatamente 1 argumento", name)));
                }
                let t = self.expr(&args[0])?;
                if name == "len" {
                    if !matches!(t, Type::Str | Type::List(_) | Type::Dict(..)) {
                        return Err(err(format!(
                            "'len' aceita str, lista ou dicionário; recebeu {}",
                            t
                        )));
                    }
                    return Ok(Type::I64);
                }
                // (tipos aceitos, tipo do resultado)
                let (accepts, result): (&[Type], Type) = match name {
                    "int" => (&[Type::F64, Type::Str], Type::I64),
                    "float" => (&[Type::I64, Type::Str], Type::F64),
                    "ord" => (&[Type::Str], Type::I64),
                    "chr" => (&[Type::I64], Type::Str),
                    "sqrt" => (&[Type::F64], Type::F64),
                    _ => (&[Type::I64, Type::F64, Type::Bool, Type::Str], Type::Str), // str
                };
                if !accepts.contains(&t) {
                    let names: Vec<String> = accepts.iter().map(|t| t.to_string()).collect();
                    return Err(err(format!(
                        "'{}' aceita {}; recebeu {}",
                        name,
                        names.join(" ou "),
                        t
                    )));
                }
                Ok(result)
            }
            _ if self.structs.contains_key(name) => self.construct(e, name, args),
            _ => {
                let i = match self.index.get(name) {
                    Some(i) => *i,
                    None => return Err(err(format!("função desconhecida '{}'", name))),
                };
                let prog = self.prog;
                let f = &prog.fns[i];
                if args.len() != f.params.len() {
                    return Err(err(format!(
                        "'{}' recebe {} argumento(s), mas recebeu {}",
                        name,
                        f.params.len(),
                        args.len()
                    )));
                }
                let mut types = Vec::new();
                for (a, (pname, pt)) in args.iter().zip(&f.params) {
                    let t = self.expr_with(a, pt.as_ref())?;
                    if t == Type::Unit {
                        return Err(CompileError::new(
                            a.line,
                            a.col,
                            "esta expressão não tem valor",
                        ));
                    }
                    if let Some(pt) = pt
                        && t != *pt
                    {
                        return Err(CompileError::new(
                            a.line,
                            a.col,
                            format!(
                                "o argumento '{}' de '{}' precisa ser {}, mas é {}",
                                pname, name, pt, t
                            ),
                        ));
                    }
                    types.push(t);
                }
                // Qual função concreta esta chamada usa: a própria, ou a cópia
                // da genérica para estes tipos de argumento.
                let target = if is_generic(f) {
                    self.instance(f, &types)
                } else {
                    self.by_name[name]
                };
                self.call_targets
                    .insert(e.id, self.fns[target].name.clone());
                self.check_fn(target)
            }
        }
    }

    /// Se `obj` é o nome de um enum (e não uma variável), o nome.
    fn enum_name<'e>(&self, obj: &'e Expr) -> Option<&'e str> {
        match &obj.kind {
            ExprKind::Var(n)
                if self.enums.contains_key(n) && !self.ctx.last().unwrap().vars.contains_key(n) =>
            {
                Some(n)
            }
            _ => None,
        }
    }

    /// Token.Mais (args = None) ou Token.Numero(3).
    fn variant(
        &mut self,
        e: &Expr,
        obj: &Expr,
        v: &str,
        args: Option<&[Expr]>,
    ) -> Result<Type, CompileError> {
        let err = |msg: String| Err(CompileError::new(e.line, e.col, msg));
        let name = self.enum_name(obj).unwrap().to_string();
        let prog = self.prog;
        let def = &prog.enums[self.enums[&name]];
        let Some(k) = def.variants.iter().position(|x| x.0 == v) else {
            return err(format!("'{}' não tem a variante '{}'", name, v));
        };
        let fields = &def.variants[k].1;
        let args = args.unwrap_or_default();
        if args.len() != fields.len() {
            let names: Vec<&str> = fields.iter().map(|(f, _)| f.as_str()).collect();
            return err(if fields.is_empty() {
                format!(
                    "{}.{} não guarda valores; escreva só {}.{}",
                    name, v, name, v
                )
            } else {
                format!(
                    "{}.{} guarda {} valor(es) ({}), mas recebeu {}",
                    name,
                    v,
                    fields.len(),
                    names.join(", "),
                    args.len()
                )
            });
        }
        for (a, (field, ft)) in args.iter().zip(fields) {
            let t = self.expr_with(a, Some(ft))?;
            if t != *ft {
                return Err(CompileError::new(
                    a.line,
                    a.col,
                    format!(
                        "o campo '{}' de {}.{} é {}, mas este valor é {}",
                        field, name, v, ft, t
                    ),
                ));
            }
        }
        self.variants.insert(e.id, (name.clone(), k));
        Ok(Type::Named(name))
    }

    /// Cria a variável `name` com o tipo `t`, ou confere o tipo se ela já existe.
    fn declare(
        &mut self,
        name: &str,
        t: &Type,
        line: usize,
        col: usize,
    ) -> Result<(), CompileError> {
        let ctx = self.ctx();
        ctx.assigned.insert(name.to_string());
        match ctx.vars.get(name) {
            Some(old) if old != t => Err(CompileError::new(
                line,
                col,
                format!("'{}' tem o tipo {}, mas aqui seria {}", name, old, t),
            )),
            Some(_) => Ok(()),
            None => {
                ctx.vars.insert(name.to_string(), t.clone());
                ctx.order.push((name.to_string(), t.clone()));
                Ok(())
            }
        }
    }

    fn match_stmt(&mut self, value: &Expr, cases: &[Case]) -> Result<(), CompileError> {
        let t = self.expr(value)?;
        let prog = self.prog;
        let enum_def = match &t {
            Type::Named(n) if self.enums.contains_key(n) => Some(&prog.enums[self.enums[n]]),
            Type::I64 | Type::Str | Type::Bool => None,
            _ => {
                return Err(CompileError::new(
                    value.line,
                    value.col,
                    format!("match funciona com int, str, bool e enums; não com {}", t),
                ));
            }
        };
        let mut any = false;
        // casos já vistos, escritos como texto ("3", "\"a\"", "Token.Mais")
        let mut seen = HashSet::new();
        let entry = self.flow_entry();
        let mut outs = Vec::new();
        for case in cases {
            let err = |msg: String| Err(CompileError::new(case.line, case.col, msg));
            if any {
                return err("este case nunca roda: o 'case _' de cima já pega tudo".into());
            }
            // cada case começa do estado de antes do match
            let ctx = self.ctx();
            ctx.assigned = entry.0.clone();
            ctx.dead = false;
            for pat in &case.pats {
                let (pt, key) = match pat {
                    Pattern::Any => {
                        any = true;
                        continue;
                    }
                    Pattern::Int(v) => (Type::I64, v.to_string()),
                    Pattern::Str(s) => (Type::Str, format!("{:?}", s)),
                    Pattern::Bool(b) => (Type::Bool, b.to_string()),
                    Pattern::Variant {
                        enum_name,
                        variant,
                        binds,
                    } => {
                        let Some(def) = enum_def.filter(|d| d.name == *enum_name) else {
                            return err(format!(
                                "o padrão {}.{} não combina com um valor do tipo {}",
                                enum_name, variant, t
                            ));
                        };
                        let Some((_, fields)) = def.variants.iter().find(|v| v.0 == *variant)
                        else {
                            return err(format!(
                                "'{}' não tem a variante '{}'",
                                enum_name, variant
                            ));
                        };
                        // sem nomes, ignora os campos: case Token.Numero:
                        if !binds.is_empty() && binds.len() != fields.len() {
                            return err(format!(
                                "{}.{} guarda {} valor(es), mas o padrão dá {} nome(s)",
                                enum_name,
                                variant,
                                fields.len(),
                                binds.len()
                            ));
                        }
                        for (b, (_, ft)) in binds.iter().zip(fields) {
                            if b != "_" {
                                self.declare(b, ft, case.line, case.col)?;
                            }
                        }
                        (t.clone(), format!("{}.{}", enum_name, variant))
                    }
                };
                if pt != t {
                    return err(format!(
                        "este padrão é {}, mas o valor do match é {}",
                        pt, t
                    ));
                }
                if !seen.insert(key.clone()) {
                    return err(format!("o caso {} aparece duas vezes", key));
                }
            }
            self.block(&case.body)?;
            let ctx = self.ctx();
            if !ctx.dead {
                outs.push(ctx.assigned.clone());
            }
        }
        // Enum sem `case _`: todas as variantes precisam aparecer.
        if let Some(def) = enum_def
            && !any
        {
            let missing: Vec<String> = def
                .variants
                .iter()
                .map(|v| format!("{}.{}", def.name, v.0))
                .filter(|k| !seen.contains(k))
                .collect();
            if !missing.is_empty() {
                return Err(CompileError::new(
                    value.line,
                    value.col,
                    format!(
                        "o match não cobre {} (escreva esses casos ou um 'case _')",
                        missing.join(", ")
                    ),
                ));
            }
        }
        // Algum valor pode não entrar em nenhum case? Não, se tem `case _`,
        // se é enum (a regra acima garante todas as variantes) ou se é bool
        // com true e false.
        let covers_all =
            any || enum_def.is_some() || (seen.contains("true") && seen.contains("false"));
        if !covers_all {
            outs.push(entry.0.clone());
        }
        self.flow_merge(entry, outs);
        Ok(())
    }

    /// Ponto(1, 2): um argumento por campo, na ordem dos campos.
    fn construct(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Result<Type, CompileError> {
        let prog = self.prog;
        let def = &prog.structs[self.structs[name]];
        if args.len() != def.fields.len() {
            let names: Vec<&str> = def.fields.iter().map(|(f, _)| f.as_str()).collect();
            return Err(CompileError::new(
                e.line,
                e.col,
                format!(
                    "'{}' tem {} campo(s) ({}), mas recebeu {} valor(es)",
                    name,
                    def.fields.len(),
                    names.join(", "),
                    args.len()
                ),
            ));
        }
        for (a, (field, ft)) in args.iter().zip(&def.fields) {
            let t = self.expr_with(a, Some(ft))?;
            if t != *ft {
                return Err(CompileError::new(
                    a.line,
                    a.col,
                    format!(
                        "o campo '{}' de '{}' é {}, mas este valor é {}",
                        field, name, ft, t
                    ),
                ));
            }
        }
        Ok(Type::Named(name.to_string()))
    }
}

/// Tipo do resultado de `lt op rt`, ou o texto do erro. Fica separado porque
/// `lista[i] += x` usa a mesma regra sem ter uma expressão `a + b` na árvore.
fn binary_type(op: BinOp, lt: Type, rt: Type) -> Result<Type, String> {
    use BinOp::*;
    Ok(match op {
        And | Or => {
            if lt != Type::Bool || rt != Type::Bool {
                return Err(format!(
                    "'and'/'or' precisam de bool dos dois lados, mas receberam {} e {}",
                    lt, rt
                ));
            }
            Type::Bool
        }
        // "a" + "b" junta os textos
        Add if lt == Type::Str && rt == Type::Str => Type::Str,
        // os dois lados com o mesmo tipo numérico; o resultado tem esse tipo
        Add | Sub | Mul | Div | Rem | Pow | FloorDiv => {
            if lt != rt || !matches!(lt, Type::I64 | Type::F64) {
                return Err(mismatch(lt, rt, "conta"));
            }
            lt
        }
        // /// aceita int e float misturados e sempre dá float
        FloatDiv => {
            if !matches!(lt, Type::I64 | Type::F64) || !matches!(rt, Type::I64 | Type::F64) {
                return Err(format!(
                    "'///' precisa de números dos dois lados, mas recebeu {} e {}",
                    lt, rt
                ));
            }
            Type::F64
        }
        BitAnd | BitOr | BitXor | Shl | Shr => {
            if lt != Type::I64 || rt != Type::I64 {
                return Err(format!(
                    "operações bit a bit só funcionam com int, mas receberam {} e {}",
                    lt, rt
                ));
            }
            Type::I64
        }
        Lt | Le | Gt | Ge => {
            if lt != rt || !matches!(lt, Type::I64 | Type::F64 | Type::Str) {
                return Err(mismatch(lt, rt, "comparação"));
            }
            Type::Bool
        }
        // x in coleção: chave de dicionário, item de lista ou pedaço de texto
        In | NotIn => {
            let ok = match &rt {
                Type::Dict(k, _) => lt == **k,
                Type::List(e) => {
                    lt == **e && matches!(lt, Type::I64 | Type::F64 | Type::Bool | Type::Str)
                }
                Type::Str => lt == Type::Str,
                _ => {
                    return Err(format!(
                        "'in' funciona com listas, textos e dicionários; não com {}",
                        rt
                    ));
                }
            };
            if !ok {
                return Err(format!("'in' não dá para procurar {} em {}", lt, rt));
            }
            Type::Bool
        }
        Eq | Ne => {
            if lt != rt || !matches!(lt, Type::I64 | Type::F64 | Type::Bool | Type::Str) {
                return Err(mismatch(lt, rt, "comparação"));
            }
            Type::Bool
        }
    })
}

/// Dá ids novos (a partir de `next`) a todas as expressões destes comandos.
fn renumber_block(stmts: &mut [Stmt], next: &mut usize) {
    for s in stmts {
        renumber_stmt(s, next);
    }
}

fn renumber_stmt(s: &mut Stmt, next: &mut usize) {
    match &mut s.kind {
        StmtKind::Assign { value, .. } => renumber_expr(value, next),
        StmtKind::Expr(e) => renumber_expr(e, next),
        StmtKind::IndexAssign {
            target,
            index,
            value,
            ..
        } => {
            renumber_expr(target, next);
            renumber_expr(index, next);
            renumber_expr(value, next);
        }
        StmtKind::FieldAssign { target, value, .. } => {
            renumber_expr(target, next);
            renumber_expr(value, next);
        }
        StmtKind::Match { value, cases } => {
            renumber_expr(value, next);
            for c in cases {
                renumber_block(&mut c.body, next);
            }
        }
        StmtKind::If {
            branches,
            else_body,
        } => {
            for (cond, body) in branches {
                renumber_expr(cond, next);
                renumber_block(body, next);
            }
            if let Some(body) = else_body {
                renumber_block(body, next);
            }
        }
        StmtKind::While { cond, body }
        | StmtKind::For {
            iter: cond, body, ..
        } => {
            renumber_expr(cond, next);
            renumber_block(body, next);
        }
        StmtKind::Return(Some(e)) => renumber_expr(e, next),
        StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => {}
    }
}

fn renumber_expr(e: &mut Expr, next: &mut usize) {
    e.id = *next;
    *next += 1;
    match &mut e.kind {
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => renumber_expr(x, next),
        ExprKind::Binary(_, l, r) => {
            renumber_expr(l, next);
            renumber_expr(r, next);
        }
        ExprKind::Call(_, args) | ExprKind::List(args) => {
            for a in args {
                renumber_expr(a, next);
            }
        }
        ExprKind::Method(obj, _, args) => {
            renumber_expr(obj, next);
            for a in args {
                renumber_expr(a, next);
            }
        }
        ExprKind::Index(value, index) => {
            renumber_expr(value, next);
            renumber_expr(index, next);
        }
        ExprKind::Dict(pairs) => {
            for (k, v) in pairs {
                renumber_expr(k, next);
                renumber_expr(v, next);
            }
        }
        ExprKind::Slice(value, start, end) => {
            renumber_expr(value, next);
            for side in [start, end].into_iter().flatten() {
                renumber_expr(side, next);
            }
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Str(_)
        | ExprKind::Var(_) => {}
    }
}

fn mismatch(l: Type, r: Type, what: &str) -> String {
    if (l == Type::Str) != (r == Type::Str) && what == "conta" {
        return format!(
            "conta não existe para {} e {}; para juntar texto com número, use str(): \"a\" + str(1)",
            l, r
        );
    }
    if l != r && matches!(l, Type::I64 | Type::F64) && matches!(r, Type::I64 | Type::F64) {
        format!(
            "{} entre {} e {}; converta um dos lados com int() ou float()",
            what, l, r
        )
    } else {
        format!("{} não existe para {} e {}", what, l, r)
    }
}
