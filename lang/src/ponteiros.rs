//! Laço de dois ponteiros: `while i < j:` (ou `<=`) com o corpo terminando
//! em `i += 1` e `j -= 1` (em qualquer ordem), como o que inverte um pedaço
//! de lista (bench/fannkuch). Cada `L[i]` e `L[j]` do corpo conferiria o
//! índice a cada volta; mas dá para provar, com uma conferência só antes do
//! laço, que nenhum sai da lista:
//!
//! - i só sobe (de 1 em 1) e j só desce, então durante o laço i >= i0 e
//!   j <= j0 (os valores na entrada);
//! - toda volta começa com i < j (ou i <= j), e os acessos vêm antes dos
//!   passos; então i e j ficam entre i0 e j0;
//! - o corpo não muda o tamanho de lista nenhuma (sem append, pop, chamada
//!   de função, nem outra lista na variável L).
//!
//! Então, se i0 >= 0 e j0 < len(L) para cada lista L, a cópia do laço sem
//! as conferências faz exatamente o mesmo. Senão (ou se o laço nem roda),
//! roda o laço normal, que para com o erro na linha certa.
//!
//! Os passos também não estouram: i + 1 <= j0 < 2^56 e j - 1 >= i0 >= 0.

use std::collections::HashSet;

use crate::ast::*;

pub struct DoisPonteiros {
    pub i: String,
    pub j: String,
    /// as listas lidas ou gravadas com L[i] ou L[j]
    pub listas: Vec<String>,
}

pub fn detecta(
    cond: &Expr,
    body: &[Stmt],
    tipo: &dyn Fn(&str) -> Option<Type>,
) -> Option<DoisPonteiros> {
    let ExprKind::Binary(BinOp::Lt | BinOp::Le, a, b) = &cond.kind else {
        return None;
    };
    let (ExprKind::Var(i), ExprKind::Var(j)) = (&a.kind, &b.kind) else {
        return None;
    };
    if i == j || tipo(i) != Some(Type::I64) || tipo(j) != Some(Type::I64) {
        return None;
    }
    // os dois últimos: i += 1 e j -= 1
    let [resto @ .., p1, p2] = body else {
        return None;
    };
    let passo = |s: &Stmt| match &s.kind {
        StmtKind::Assign { name, value, .. } => match &value.kind {
            ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), x, um)
                if matches!(&x.kind, ExprKind::Var(n) if n == name)
                    && matches!(um.kind, ExprKind::Int(1)) =>
            {
                Some((name.clone(), *op))
            }
            _ => None,
        },
        _ => None,
    };
    let (q1, q2) = (passo(p1)?, passo(p2)?);
    let sobe = (i.clone(), BinOp::Add);
    let desce = (j.clone(), BinOp::Sub);
    if !((q1 == sobe && q2 == desce) || (q1 == desce && q2 == sobe)) {
        return None;
    }
    let mut v = Visita {
        i,
        j,
        tipo,
        listas: Vec::new(),
        ok: true,
    };
    for s in resto {
        v.stmt(s);
    }
    if !v.ok || v.listas.is_empty() {
        return None;
    }
    // nenhuma das listas recebe outra lista no corpo
    let mut atribuidas = HashSet::new();
    for s in resto {
        if let StmtKind::Assign { name, .. } = &s.kind {
            atribuidas.insert(name.clone());
        }
    }
    if v.listas.iter().any(|l| atribuidas.contains(l)) {
        return None;
    }
    Some(DoisPonteiros {
        i: i.clone(),
        j: j.clone(),
        listas: v.listas,
    })
}

struct Visita<'a> {
    i: &'a str,
    j: &'a str,
    tipo: &'a dyn Fn(&str) -> Option<Type>,
    listas: Vec<String>,
    /// false: o corpo faz algo fora do que dá para provar
    ok: bool,
}

impl Visita<'_> {
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Assign { name, value, .. } => {
                if name == self.i || name == self.j {
                    self.ok = false;
                }
                self.expr(value);
            }
            StmtKind::Expr(e) => self.expr(e),
            StmtKind::IndexAssign {
                target,
                index,
                value,
                ..
            } => {
                // só lista (um dicionário pode chamar o runtime e crescer,
                // mas isso não muda lista nenhuma; fica de fora por simples)
                if !matches!(&target.kind, ExprKind::Var(n)
                    if matches!((self.tipo)(n), Some(Type::List(_))))
                {
                    self.ok = false;
                }
                self.indexa(target, index);
                self.expr(index);
                self.expr(value);
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                for (c, b) in branches {
                    self.expr(c);
                    for s in b {
                        self.stmt(s);
                    }
                }
                for s in else_body.iter().flatten() {
                    self.stmt(s);
                }
            }
            StmtKind::Pass | StmtKind::Break | StmtKind::Continue => {}
            // laços, match, return, campos: fora, por simples
            _ => self.ok = false,
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Var(_) => {}
            ExprKind::Unary(_, x) => self.expr(x),
            ExprKind::Binary(op, l, r) => {
                // `in` com dicionário chama o runtime; fora, por simples
                if matches!(op, BinOp::In | BinOp::NotIn) {
                    self.ok = false;
                }
                self.expr(l);
                self.expr(r);
            }
            ExprKind::Index(b, i) => {
                if !matches!(&b.kind, ExprKind::Var(n)
                    if matches!((self.tipo)(n), Some(Type::List(_))))
                {
                    self.ok = false;
                }
                self.indexa(b, i);
                self.expr(b);
                self.expr(i);
            }
            // chamadas (podem mudar o tamanho de uma lista), métodos
            // (append, pop), textos, listas e dicionários novos: fora
            _ => self.ok = false,
        }
    }

    /// L[i] ou L[j]: guarda L
    fn indexa(&mut self, b: &Expr, i: &Expr) {
        if let (ExprKind::Var(l), ExprKind::Var(v)) = (&b.kind, &i.kind)
            && (v == self.i || v == self.j)
            && !self.listas.contains(l)
        {
            self.listas.push(l.clone());
        }
    }
}
