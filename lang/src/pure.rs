//! Funções puras: as que só fazem contas com `int`, `float` e `bool`, sem
//! mexer em memória fora delas (nada de textos, listas, dicionários, structs,
//! print, arquivos...).
//!
//! O gerador marca essas funções como `memory(none)` no LLVM IR. Sem a marca,
//! o LLVM só descobre que uma função recursiva é pura depois de já ter
//! otimizado o corpo dela, tarde demais para juntar chamadas repetidas: em
//! `fib`, `fib(n-3)` aparece duas vezes depois do inlining recursivo, e só
//! com a marca ele é calculado uma vez.
//!
//! Uma conta que estoura ou divide por zero continua parando o programa: as
//! funções de erro também são `memory(none)` (elas nunca voltam).

use std::collections::HashSet;

use crate::ast::*;
use crate::checker::Checked;

/// Nomes das funções concretas puras. Começa supondo que toda função com
/// parâmetros e retorno simples é pura e vai tirando as que fazem outra
/// coisa, até não mudar mais (assim funções recursivas entram).
pub fn pure_functions(checked: &Checked) -> HashSet<String> {
    let mut pure: HashSet<String> = checked
        .fns
        .iter()
        .filter(|f| {
            let sig = &checked.sigs[&f.name];
            sig.params.iter().all(scalar) && (scalar(&sig.ret) || sig.ret == Type::Unit)
        })
        .map(|f| f.name.clone())
        .collect();
    loop {
        let before = pure.len();
        let still: HashSet<String> = checked
            .fns
            .iter()
            .filter(|f| pure.contains(&f.name))
            .filter(|f| {
                let c = Ctx {
                    checked,
                    pure: &pure,
                };
                c.block(&f.body)
            })
            .map(|f| f.name.clone())
            .collect();
        pure = still;
        if pure.len() == before {
            return pure;
        }
    }
}

fn scalar(t: &Type) -> bool {
    matches!(t, Type::I64 | Type::F64 | Type::Bool)
}

struct Ctx<'a> {
    checked: &'a Checked,
    pure: &'a HashSet<String>,
}

impl Ctx<'_> {
    fn block(&self, body: &[Stmt]) -> bool {
        body.iter().all(|s| self.stmt(s))
    }

    fn stmt(&self, s: &Stmt) -> bool {
        match &s.kind {
            StmtKind::Assign { value, .. } => self.expr(value),
            // print(x) e companhia não são puras; uma chamada a uma função
            // pura que não devolve nada é
            StmtKind::Expr(e) => self.expr(e) || self.unit_call(e),
            StmtKind::IndexAssign { .. } | StmtKind::FieldAssign { .. } => false,
            StmtKind::Match { value, cases } => {
                // só match de int e bool: os de texto leem os textos dos padrões
                matches!(self.ty(value), Type::I64 | Type::Bool)
                    && self.expr(value)
                    && cases.iter().all(|c| {
                        c.pats
                            .iter()
                            .all(|p| matches!(p, Pattern::Any | Pattern::Int(_) | Pattern::Bool(_)))
                            && self.block(&c.body)
                    })
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                branches.iter().all(|(c, b)| self.expr(c) && self.block(b))
                    && else_body.as_deref().is_none_or(|b| self.block(b))
            }
            StmtKind::While { cond, body } => self.expr(cond) && self.block(body),
            // só for com range: os outros leem uma lista, texto ou dicionário
            StmtKind::For { iter, body, .. } => match &iter.kind {
                ExprKind::Call(name, args) if name == "range" => {
                    args.iter().all(|a| self.expr(a)) && self.block(body)
                }
                _ => false,
            },
            StmtKind::Return(Some(e)) => self.expr(e),
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Pass => true,
        }
    }

    fn ty(&self, e: &Expr) -> &Type {
        &self.checked.expr_types[e.id]
    }

    /// Chamada a uma função pura que não devolve nada.
    fn unit_call(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Call(_, args) => self.target_is_pure(e) && args.iter().all(|a| self.expr(a)),
            _ => false,
        }
    }

    fn target_is_pure(&self, e: &Expr) -> bool {
        self.checked
            .call_targets
            .get(&e.id)
            .is_some_and(|t| self.pure.contains(t))
    }

    /// Expressão pura: o resultado e cada pedaço são int, float ou bool, e as
    /// únicas chamadas são int(), float() e funções puras.
    fn expr(&self, e: &Expr) -> bool {
        if !scalar(self.ty(e)) {
            return false;
        }
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Var(_) => true,
            ExprKind::Unary(_, x) => self.expr(x),
            ExprKind::Binary(_, a, b) => self.expr(a) && self.expr(b),
            ExprKind::Call(name, args) => {
                let ok_target = if self.checked.call_targets.contains_key(&e.id) {
                    self.target_is_pure(e)
                } else {
                    matches!(name.as_str(), "int" | "float")
                };
                ok_target && args.iter().all(|a| self.expr(a))
            }
            _ => false,
        }
    }
}
