//! Duas voltas de um laço ao mesmo tempo (bench/mandel).
//!
//! `for x in range(...)` cujo corpo é: umas atribuições (pre), um `while`
//! que repete uma conta até uma condição falhar, e depois o resto (pos):
//!
//!     for x in range(n):
//!         cr = 2.0 * float(x) / float(n) - 1.5      # pre
//!         zr = 0.0
//!         k = 0
//!         while k < 50 and zr * zr + zi * zi <= 4.0:
//!             ...                                   # cada conta espera a anterior
//!             k += 1
//!         if k == 50:                               # pos
//!             total += 1
//!
//! Cada conta do while espera a anterior (zr novo sai de zr velho), e o
//! processador fica a maior parte do tempo esperando. Mas a volta x e a
//! volta x + 1 não dependem uma da outra: rodando as duas no mesmo while
//! (as contas de uma enchem as esperas da outra), o laço anda quase duas
//! vezes mais rápido. O C não faz isso sozinho.
//!
//! Para o programa ver exatamente o mesmo, só quando:
//! - pre, a condição e o corpo do while só fazem contas que nunca param o
//!   programa (float, comparações, `float(int)`, e `k += 1` com `k < N` na
//!   condição): assim nenhum erro muda de ordem;
//! - eles só escrevem variáveis "da volta" (int, float ou bool), cada uma
//!   recebendo valor antes de ser lida na mesma volta; e só leem, de fora,
//!   variáveis que pos não muda;
//! - pos não sai do laço (break, continue, return), não tem laço e não chama
//!   função do programa. Pos roda para x e depois para x + 1, na ordem de
//!   sempre; as contas de x + 1 feitas antes do pos de x não aparecem em
//!   lugar nenhum.
//!
//! Cada conta de cada volta é feita na mesma ordem de sempre, então até os
//! floats dão os mesmos bits. Depois do laço, as variáveis ficam com os
//! valores da última volta, como sempre.

use std::collections::HashSet;

use crate::ast::*;

pub struct Intercala<'a> {
    pub pre: &'a [Stmt],
    pub cond: &'a Expr,
    pub corpo: &'a [Stmt],
    pub pos: &'a [Stmt],
    /// variáveis da volta (cada volta tem as suas) que pre define
    pub locais: Vec<String>,
    /// variáveis da volta que só o corpo do while define: depois de uma
    /// volta em que o while não rodou, ficam com o valor da volta anterior
    pub so_corpo: Vec<String>,
    /// variáveis cujo `v += 1` no corpo do while nunca estoura
    pub contadores: Vec<String>,
}

pub fn detecta<'a>(
    var: &str,
    body: &'a [Stmt],
    tipo_var: &dyn Fn(&str) -> Option<Type>,
    tipo: &dyn Fn(&Expr) -> Type,
    eh_funcao: &dyn Fn(&str) -> bool,
) -> Option<Intercala<'a>> {
    let w = body
        .iter()
        .position(|s| matches!(s.kind, StmtKind::While { .. }))?;
    let (pre, resto) = body.split_at(w);
    let (ws, pos) = resto.split_first()?;
    let StmtKind::While { cond, body: corpo } = &ws.kind else {
        return None;
    };
    let escalar = |t: Option<Type>| matches!(t, Some(Type::I64 | Type::F64 | Type::Bool));
    // pre e corpo: só atribuições a variáveis escalares
    let mut locais: Vec<String> = Vec::new();
    for s in pre.iter().chain(corpo.iter()) {
        let StmtKind::Assign { name, .. } = &s.kind else {
            return None;
        };
        if name == var || !escalar(tipo_var(name)) {
            return None;
        }
        if !locais.contains(name) {
            locais.push(name.clone());
        }
    }
    let contadores = contadores(pre, cond, corpo);
    let c = Confere {
        tipo,
        tipo_var,
        contadores: &contadores,
    };
    // tudo de pre, da condição e do corpo nunca para o programa
    for s in pre {
        if let StmtKind::Assign { value, .. } = &s.kind
            && !c.infalivel(value)
        {
            return None;
        }
    }
    if !c.infalivel(cond) {
        return None;
    }
    for s in corpo {
        if let StmtKind::Assign { name, value, .. } = &s.kind
            && !c.infalivel(value)
            && !c.passo_contador(name, value)
        {
            return None;
        }
    }
    // cada variável da volta recebe valor antes de ser lida
    let eh_local = |n: &str| locais.iter().any(|l| l == n);
    let mut definidas: HashSet<String> = HashSet::new();
    let mut lidas_de_fora: HashSet<String> = HashSet::new();
    let confere_leitura = |e: &Expr, def: &HashSet<String>, fora: &mut HashSet<String>| {
        let mut ok = true;
        lidas(e, &mut |n| {
            if eh_local(n) {
                if !def.contains(n) {
                    ok = false;
                }
            } else {
                fora.insert(n.to_string());
            }
        });
        ok
    };
    for s in pre {
        if let StmtKind::Assign { name, value, .. } = &s.kind {
            if !confere_leitura(value, &definidas, &mut lidas_de_fora) {
                return None;
            }
            definidas.insert(name.clone());
        }
    }
    if !confere_leitura(cond, &definidas, &mut lidas_de_fora) {
        return None;
    }
    let mut no_corpo = definidas.clone();
    for s in corpo {
        if let StmtKind::Assign { name, value, .. } = &s.kind {
            if !confere_leitura(value, &no_corpo, &mut lidas_de_fora) {
                return None;
            }
            no_corpo.insert(name.clone());
        }
    }
    // pos: sem sair do laço, sem laço, sem função do programa; só lê as
    // variáveis da volta que pre definiu; não muda o que as voltas leem
    let mut escritas: HashSet<String> = HashSet::new();
    let mut lidas_pos: Vec<String> = Vec::new();
    let mut ok = true;
    for s in pos {
        confere_pos(s, &mut escritas, &mut ok, eh_funcao, &mut |e| {
            lidas(e, &mut |n| lidas_pos.push(n.to_string()))
        });
    }
    if !ok
        || lidas_pos
            .iter()
            .any(|n| eh_local(n) && !definidas.contains(n))
        || escritas.contains(var)
        || escritas.iter().any(|n| eh_local(n))
        || lidas_de_fora.iter().any(|n| escritas.contains(n))
    {
        return None;
    }
    let so_corpo: Vec<String> = locais
        .iter()
        .filter(|n| !definidas.contains(*n))
        .cloned()
        .collect();
    let locais: Vec<String> = locais
        .into_iter()
        .filter(|n| definidas.contains(n))
        .collect();
    Some(Intercala {
        pre,
        cond,
        corpo,
        pos,
        locais,
        so_corpo,
        contadores,
    })
}

/// Variáveis v com: `v = <int fixo>` em pre (uma vez), `v += 1` no corpo do
/// while (uma vez, e nenhuma outra atribuição), e `v < N` ou `v <= N` (N
/// int fixo menor que o máximo) como uma das partes `and` da condição.
/// Dentro do corpo, antes do passo, v <= N; então v + 1 cabe.
fn contadores(pre: &[Stmt], cond: &Expr, corpo: &[Stmt]) -> Vec<String> {
    let mut partes = Vec::new();
    partes_and(cond, &mut partes);
    let mut r = Vec::new();
    for p in partes {
        let ExprKind::Binary(BinOp::Lt | BinOp::Le, v, n) = &p.kind else {
            continue;
        };
        let (ExprKind::Var(v), ExprKind::Int(n)) = (&v.kind, &n.kind) else {
            continue;
        };
        if *n == i64::MAX {
            continue;
        }
        fn atrib<'b>(b: &'b [Stmt], v: &str) -> Vec<&'b Expr> {
            b.iter()
                .filter_map(|s| match &s.kind {
                    StmtKind::Assign { name, value, .. } if name == v => Some(value),
                    _ => None,
                })
                .collect()
        }
        let (ap, ac) = (atrib(pre, v), atrib(corpo, v));
        let inicio_fixo = matches!(ap.as_slice(), [e] if matches!(e.kind, ExprKind::Int(_)));
        let passo = matches!(ac.as_slice(), [e] if matches!(&e.kind,
            ExprKind::Binary(BinOp::Add, x, um)
                if matches!(&x.kind, ExprKind::Var(n) if n == v)
                    && matches!(um.kind, ExprKind::Int(1))));
        if inicio_fixo && passo && !r.contains(v) {
            r.push(v.clone());
        }
    }
    r
}

fn partes_and<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    match &e.kind {
        ExprKind::Binary(BinOp::And, l, r) => {
            partes_and(l, out);
            partes_and(r, out);
        }
        _ => out.push(e),
    }
}

struct Confere<'a> {
    tipo: &'a dyn Fn(&Expr) -> Type,
    tipo_var: &'a dyn Fn(&str) -> Option<Type>,
    contadores: &'a [String],
}

impl Confere<'_> {
    /// A conta nunca para o programa?
    fn infalivel(&self, e: &Expr) -> bool {
        let t = (self.tipo)(e);
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) => true,
            ExprKind::Var(n) => {
                matches!((self.tipo_var)(n), Some(Type::I64 | Type::F64 | Type::Bool))
            }
            ExprKind::Unary(UnOp::Neg, x) => t == Type::F64 && self.infalivel(x),
            ExprKind::Unary(UnOp::Not, x) => self.infalivel(x),
            ExprKind::Binary(op, l, r) => {
                let (tl, tr) = ((self.tipo)(l), (self.tipo)(r));
                let ok = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::FloatDiv => {
                        tl == Type::F64 && tr == Type::F64
                    }
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne => {
                        tl == tr && matches!(tl, Type::I64 | Type::F64 | Type::Bool)
                    }
                    BinOp::And | BinOp::Or => true,
                    _ => false,
                };
                ok && self.infalivel(l) && self.infalivel(r)
            }
            ExprKind::Call(f, args) if f == "float" => {
                matches!(args.as_slice(), [a] if (self.tipo)(a) == Type::I64 && self.infalivel(a))
            }
            _ => false,
        }
    }

    /// `v = v + 1` de um contador (veja contadores)
    fn passo_contador(&self, name: &str, value: &Expr) -> bool {
        self.contadores.iter().any(|c| c == name)
            && matches!(&value.kind, ExprKind::Binary(BinOp::Add, x, um)
                if matches!(&x.kind, ExprKind::Var(n) if n == name)
                    && matches!(um.kind, ExprKind::Int(1)))
    }
}

/// Chama f com o nome de cada variável lida em e.
pub fn lidas(e: &Expr, f: &mut dyn FnMut(&str)) {
    match &e.kind {
        ExprKind::Var(n) => f(n),
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => lidas(x, f),
        ExprKind::Binary(_, l, r) | ExprKind::Index(l, r) => {
            lidas(l, f);
            lidas(r, f);
        }
        ExprKind::Call(_, a) | ExprKind::List(a) => a.iter().for_each(|x| lidas(x, f)),
        ExprKind::Method(o, _, a) => {
            lidas(o, f);
            a.iter().for_each(|x| lidas(x, f));
        }
        ExprKind::Slice(b, x, y) => {
            lidas(b, f);
            for z in [x, y].into_iter().flatten() {
                lidas(z, f);
            }
        }
        ExprKind::Dict(p) => p.iter().for_each(|(k, v)| {
            lidas(k, f);
            lidas(v, f);
        }),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) => {}
    }
}

/// Confere uma instrução de pos: anota as variáveis escritas, marca ok =
/// false se ela sai do laço, tem laço ou chama função do programa, e passa
/// cada expressão para `le`.
fn confere_pos(
    s: &Stmt,
    escritas: &mut HashSet<String>,
    ok: &mut bool,
    eh_funcao: &dyn Fn(&str) -> bool,
    le: &mut dyn FnMut(&Expr),
) {
    fn expr(e: &Expr, ok: &mut bool, eh_funcao: &dyn Fn(&str) -> bool, le: &mut dyn FnMut(&Expr)) {
        if chama_funcao(e, eh_funcao) {
            *ok = false;
        }
        le(e);
    }
    match &s.kind {
        StmtKind::Assign { name, value, .. } => {
            escritas.insert(name.clone());
            expr(value, ok, eh_funcao, le);
        }
        StmtKind::Expr(e) => expr(e, ok, eh_funcao, le),
        StmtKind::IndexAssign {
            target,
            index,
            value,
            ..
        } => {
            if let ExprKind::Var(n) = &target.kind {
                escritas.insert(n.clone());
            }
            expr(target, ok, eh_funcao, le);
            expr(index, ok, eh_funcao, le);
            expr(value, ok, eh_funcao, le);
        }
        StmtKind::If {
            branches,
            else_body,
        } => {
            for (c, b) in branches {
                expr(c, ok, eh_funcao, le);
                for s in b {
                    confere_pos(s, escritas, ok, eh_funcao, le);
                }
            }
            for s in else_body.iter().flatten() {
                confere_pos(s, escritas, ok, eh_funcao, le);
            }
        }
        StmtKind::Pass => {}
        _ => *ok = false,
    }
}

fn chama_funcao(e: &Expr, eh_funcao: &dyn Fn(&str) -> bool) -> bool {
    let mut achou = false;
    visita(e, &mut |x| {
        if let ExprKind::Call(f, _) = &x.kind
            && eh_funcao(f)
        {
            achou = true;
        }
    });
    achou
}

fn visita(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => visita(x, f),
        ExprKind::Binary(_, l, r) | ExprKind::Index(l, r) => {
            visita(l, f);
            visita(r, f);
        }
        ExprKind::Call(_, a) | ExprKind::List(a) => a.iter().for_each(|x| visita(x, f)),
        ExprKind::Method(o, _, a) => {
            visita(o, f);
            a.iter().for_each(|x| visita(x, f));
        }
        ExprKind::Slice(b, x, y) => {
            visita(b, f);
            for z in [x, y].into_iter().flatten() {
                visita(z, f);
            }
        }
        ExprKind::Dict(p) => p.iter().for_each(|(k, v)| {
            visita(k, f);
            visita(v, f);
        }),
        _ => {}
    }
}
