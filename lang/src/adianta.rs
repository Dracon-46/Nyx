//! Adiantar a leitura de dicionários grandes num laço (prefetch).
//!
//! Num laço `for i in range(...)` que procura `d[f(i)]` (ou `d.get(f(i), x)`,
//! `f(i) in d`, `d[f(i)] = v`), cada busca num dicionário que não cabe no
//! cache espera duas leituras da memória, uma depois da outra: o lugar da
//! chave na tabela e, com o que está nele, a entrada. São uns 80 ns cada,
//! e o processador fica parado esperando.
//!
//! Mas a chave da volta i + D já é conhecida na volta i: é f(i + D). Então,
//! a cada volta, o código gerado pede à memória, sem esperar a resposta:
//! - o lugar da chave f(i + 2D) na tabela;
//! - a entrada da chave f(i + D), cujo lugar foi pedido D voltas atrás e
//!   já deve estar no cache.
//!
//! Quando a volta chega em f(i), as duas leituras já estão no cache. O C
//! não faz isso sozinho: o compilador dele não sabe o que é um dicionário.
//!
//! Pedir não muda nada que o programa veja: a instrução de prefetch nunca
//! falha, nem com um endereço errado. Por isso a conta de f(i + D) é feita
//! sem conferir estouro (dá a volta), e nunca divide por variável (uma
//! divisão por zero pararia o programa). Uma chave errada só faz o pedido
//! ser inútil.
//!
//! Aqui só se escolhe o que adiantar. O codegen emite as contas, e o
//! helper @nyx_dict_adianta faz os pedidos, só quando o dicionário é grande
//! (num pequeno, tudo já está no cache, e as contas a mais só custariam).

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::rapido;

/// Uma busca a adiantar: o dicionário (variável local, chave int) e a chave,
/// escrita só com números, a variável do laço e variáveis int lidas na hora.
pub struct Busca {
    pub dict: String,
    pub chave: Expr,
}

/// As buscas do corpo do laço `for var in range(...)` que dá para adiantar,
/// sem repetir. `tipo` diz o tipo de uma variável local (None: não é local).
pub fn buscas(var: &str, body: &[Stmt], tipo: &dyn Fn(&str) -> Option<Type>) -> Vec<Busca> {
    let mut atrib: HashMap<String, usize> = HashMap::new();
    conta_atribuicoes(body, &mut atrib);
    let mut v = Visita {
        var,
        tipo,
        atrib,
        subst: HashMap::new(),
        achadas: Vec::new(),
        vistas: HashSet::new(),
    };
    for s in body {
        v.stmt(s);
        // `k = conta(i)` no corpo do laço, uma vez só e fora de if: nas
        // instruções depois dela, k é essa conta
        if let StmtKind::Assign { name, value, .. } = &s.kind {
            v.subst.remove(name);
            if v.atrib.get(name) == Some(&1)
                && name != var
                && v.tipo(name) == Some(Type::I64)
                && let Some(e) = v.troca(value)
            {
                v.subst.insert(name.clone(), e);
            }
        }
    }
    v.achadas
}

/// Quantas vezes cada variável recebe valor no corpo (contando dentro de if,
/// match e laços).
fn conta_atribuicoes(body: &[Stmt], n: &mut HashMap<String, usize>) {
    for s in body {
        match &s.kind {
            StmtKind::Assign { name, .. } => *n.entry(name.clone()).or_default() += 1,
            StmtKind::If {
                branches,
                else_body,
            } => {
                for (_, b) in branches {
                    conta_atribuicoes(b, n);
                }
                if let Some(b) = else_body {
                    conta_atribuicoes(b, n);
                }
            }
            StmtKind::Match { cases, .. } => {
                for c in cases {
                    // as variáveis dos padrões também recebem valor
                    for p in &c.pats {
                        for nome in pattern_vars(p) {
                            *n.entry(nome).or_default() += 2;
                        }
                    }
                    conta_atribuicoes(&c.body, n);
                }
            }
            StmtKind::While { body, .. } => conta_atribuicoes(body, n),
            StmtKind::For { var, body, .. } => {
                *n.entry(var.clone()).or_default() += 2;
                conta_atribuicoes(body, n);
            }
            _ => {}
        }
    }
}

fn pattern_vars(p: &Pattern) -> Vec<String> {
    match p {
        Pattern::Variant { binds, .. } => binds.clone(),
        _ => Vec::new(),
    }
}

struct Visita<'a> {
    var: &'a str,
    tipo: &'a dyn Fn(&str) -> Option<Type>,
    atrib: HashMap<String, usize>,
    /// variáveis que valem uma conta da variável do laço (veja buscas)
    subst: HashMap<String, Expr>,
    achadas: Vec<Busca>,
    vistas: HashSet<(String, String)>,
}

impl Visita<'_> {
    fn tipo(&self, n: &str) -> Option<Type> {
        (self.tipo)(n)
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Assign { value, .. } => self.expr(value),
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => self.expr(e),
            StmtKind::IndexAssign {
                target,
                index,
                value,
                ..
            } => {
                self.expr(value);
                self.expr(index);
                self.expr(target);
                self.busca(target, index);
            }
            StmtKind::FieldAssign { target, value, .. } => {
                self.expr(target);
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
            StmtKind::Match { value, cases } => {
                self.expr(value);
                for c in cases {
                    for s in &c.body {
                        self.stmt(s);
                    }
                }
            }
            // laço dentro do laço: as chaves dele mudam a cada volta dele,
            // e não só com a variável deste
            StmtKind::While { .. } | StmtKind::For { .. } => {}
            StmtKind::Return(None) | StmtKind::Pass | StmtKind::Break | StmtKind::Continue => {}
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Method(obj, m, args) => {
                self.expr(obj);
                for a in args {
                    self.expr(a);
                }
                if m == "get" && args.len() == 2 {
                    self.busca(obj, &args[0]);
                }
            }
            ExprKind::Index(b, i) => {
                self.expr(b);
                self.expr(i);
                self.busca(b, i);
            }
            ExprKind::Binary(op, l, r) => {
                self.expr(l);
                self.expr(r);
                if matches!(op, BinOp::In | BinOp::NotIn) {
                    self.busca(r, l);
                }
            }
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) => self.expr(x),
            ExprKind::Call(_, args) | ExprKind::List(args) => {
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Slice(b, x, y) => {
                self.expr(b);
                for z in [x, y].into_iter().flatten() {
                    self.expr(z);
                }
            }
            ExprKind::Dict(pares) => {
                for (k, v) in pares {
                    self.expr(k);
                    self.expr(v);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Var(_) => {}
        }
    }

    /// `d[chave]` (ou get, in, atribuição): guarda, se d é um dicionário de
    /// chave int numa variável local e a chave é uma conta da variável do
    /// laço.
    fn busca(&mut self, d: &Expr, chave: &Expr) {
        let ExprKind::Var(dn) = &d.kind else {
            return;
        };
        if !matches!(self.tipo(dn), Some(Type::Dict(k, _)) if *k == Type::I64) {
            return;
        }
        let Some(c) = self.troca(chave) else {
            return;
        };
        if !usa(&c, self.var) {
            return;
        }
        if self.vistas.insert((dn.clone(), rapido::chave(&c))) {
            self.achadas.push(Busca {
                dict: dn.clone(),
                chave: c,
            });
        }
    }

    /// A conta e com as variáveis de subst trocadas pelas contas delas, se
    /// ela só tem números, variáveis int e operações que nunca param o
    /// programa quando feitas sem conferir (veja o começo do arquivo).
    fn troca(&self, e: &Expr) -> Option<Expr> {
        let kind = match &e.kind {
            ExprKind::Int(_) => e.kind.clone(),
            ExprKind::Var(n) => {
                if let Some(x) = self.subst.get(n) {
                    return Some(x.clone());
                }
                if self.tipo(n) != Some(Type::I64) {
                    return None;
                }
                e.kind.clone()
            }
            ExprKind::Unary(op @ (UnOp::Neg | UnOp::BitNot), x) => {
                ExprKind::Unary(*op, Box::new(self.troca(x)?))
            }
            ExprKind::Binary(op, l, r) => {
                let ok = match (op, &r.kind) {
                    (
                        BinOp::Add
                        | BinOp::Sub
                        | BinOp::Mul
                        | BinOp::BitAnd
                        | BinOp::BitOr
                        | BinOp::BitXor,
                        _,
                    ) => true,
                    // divisão só por número fixo (nem 0, nem -1: -2^63 / -1
                    // também pararia o programa)
                    (BinOp::Div | BinOp::Rem | BinOp::FloorDiv, ExprKind::Int(c)) => {
                        *c != 0 && *c != -1
                    }
                    (BinOp::Shl | BinOp::Shr, ExprKind::Int(c)) => (0..64).contains(c),
                    _ => false,
                };
                if !ok {
                    return None;
                }
                ExprKind::Binary(*op, Box::new(self.troca(l)?), Box::new(self.troca(r)?))
            }
            _ => return None,
        };
        Some(Expr {
            id: e.id,
            kind,
            line: e.line,
            col: e.col,
        })
    }
}

/// A conta cita a variável v?
fn usa(e: &Expr, v: &str) -> bool {
    match &e.kind {
        ExprKind::Var(n) => n == v,
        ExprKind::Unary(_, x) => usa(x, v),
        ExprKind::Binary(_, l, r) => usa(l, v) || usa(r, v),
        _ => false,
    }
}
