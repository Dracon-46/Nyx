//! Laço rápido: análise de um `for v in range(...)` para gerar uma segunda
//! cópia do laço, sem as conferências que a cada volta dariam sempre certo.
//!
//! A ideia: antes do laço, o programa confere UMA vez coisas que valem para
//! todas as voltas. Se valem, roda a cópia rápida; se não, roda o laço normal,
//! que confere tudo a cada volta e para com o erro na linha certa. Nos dois
//! casos o programa faz exatamente a mesma coisa: a cópia rápida só é usada
//! quando ficou provado que nenhuma conferência dela daria erro.
//!
//! O que é conferido antes do laço (veja `Gen::for_rapido` em codegen.rs):
//! - o contador fica em [0, M], com M escolhido para cada laço (veja
//!   `LIMITES`): então contas com ele e números fixos, como `i * 7` ou
//!   `(i * 7) % 13`, têm resultado conhecido e não estouram;
//! - cada `lista[v + base]` fica dentro da lista em todas as voltas: basta
//!   conferir a primeira e a última volta, porque o índice só cresce;
//! - cada acumulador (`total += conta`) não estoura: a conta tem resultado
//!   entre dois números conhecidos, e o laço dá um número conhecido de voltas;
//! - cada lista com append solto no corpo ganha, de uma vez, o espaço de todos
//!   os appends do laço; aí o append da cópia rápida só grava o item.
//!
//! O mesmo vale para um `while v < fim:` que termina em `v += passo` (veja
//! `contador_while`): fim e passo são calculados uma vez, antes do laço.
//!
//! Este arquivo só olha a árvore; quem gera o código é o codegen.rs.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::checker::Checked;

/// Maior valor do contador na cópia rápida, no mínimo: o laço só usa a
/// cópia rápida se 0 <= início e fim <= M + 1, em que M é CONTADOR_MAX ou um
/// dos LIMITES maiores. Também é o maior passo de um while contador.
pub const CONTADOR_MAX: i128 = (1 << 31) - 1;

/// Limites maiores para o contador, do maior para o menor. Cada laço usa o
/// maior com que o plano fica igual ao feito com CONTADOR_MAX: as mesmas
/// contas provadas sem estouro, os mesmos acessos e acumuladores. Assim um
/// laço de mais de 2^31 voltas, como `for i in range(40000000000)`, também
/// tem cópia rápida, e nenhum laço perde nada por isso (com `i * i`, por
/// exemplo, só CONTADOR_MAX serve).
const LIMITES: [i128; 4] = [1 << 62, 1 << 56, 1 << 48, 1 << 40];

/// Como um índice de lista anda dentro do laço.
#[derive(Clone)]
pub enum Indice {
    /// `v + base` (ou `v` sozinho, ou `base + v`); com `menos`, `v - base`.
    /// `base` não muda durante o laço.
    Contador { base: Option<Expr>, menos: bool },
    /// Uma conta com resultado sempre entre estes dois números, como
    /// `(i * 7) % 13`, que fica entre 0 e 12.
    Faixa(i128, i128),
}

/// Um jeito de indexar uma lista dentro do laço, conferido antes dele.
#[derive(Clone)]
pub struct Acesso {
    pub lista: String,
    pub indice: Indice,
    /// Identifica o acesso (lista e forma do índice, sem a posição no
    /// arquivo): dois `c[i * n + j]` no mesmo laço são um acesso só.
    pub chave: String,
}

pub struct Plano {
    /// O contador fica em [0, contador_max] na cópia rápida.
    pub contador_max: i128,
    pub acessos: Vec<Acesso>,
    /// Acumuladores: nome e quanto, no mínimo e no máximo, uma volta inteira
    /// pode somar a ele.
    pub acumula: Vec<(String, i128, i128)>,
    /// Listas que recebem append em toda volta: nome e quantos appends por
    /// volta. Antes do laço a lista ganha espaço para todos eles, e na cópia
    /// rápida o append só grava, sem ver se a lista encheu.
    pub reservas: Vec<(String, i64)>,
}

impl Plano {
    pub fn acumulador(&self, nome: &str) -> bool {
        self.acumula.iter().any(|(n, _, _)| n == nome)
    }
}

/// Analisa o laço `for var in range(...)` com este corpo. `tipo` dá o tipo de
/// uma variável da função. Devolve None quando a cópia rápida não ganharia
/// nada ou não pode ser feita. Com `exige_ganho` falso (laço while), devolve
/// um plano mesmo vazio: ali a cópia rápida já ganha no próprio contador.
pub fn planeja(
    var: &str,
    body: &[Stmt],
    checked: &Checked,
    pure: &HashSet<String>,
    tipo: &dyn Fn(&str) -> Option<Type>,
    exige_ganho: bool,
) -> Option<Plano> {
    let mut v = Visita::default();
    v.bloco(body);
    let base = plano_com(
        CONTADOR_MAX,
        var,
        body,
        &v,
        checked,
        pure,
        tipo,
        exige_ganho,
    )?;
    // O que o plano prova: as faixas dos índices e dos acumuladores (uma
    // faixa maior podia fazer a conferência antes do laço falhar onde hoje
    // passa), as reservas e quantas contas ficam sem conferir.
    let resumo = |p: &Plano| {
        let indices: Vec<Option<(i128, i128)>> = p
            .acessos
            .iter()
            .map(|a| match a.indice {
                Indice::Faixa(lo, hi) => Some((lo, hi)),
                Indice::Contador { .. } => None,
            })
            .collect();
        let contas = v
            .contas
            .iter()
            .filter(|e| faixa(e, var, p.contador_max).is_some())
            .count();
        (indices, p.acumula.clone(), p.reservas.len(), contas)
    };
    let quer = resumo(&base);
    for m in LIMITES {
        if let Some(p) = plano_com(m, var, body, &v, checked, pure, tipo, exige_ganho)
            && resumo(&p) == quer
        {
            return Some(p);
        }
    }
    Some(base)
}

/// O plano com o contador em [0, max]. `v` é a visita ao corpo.
#[allow(clippy::too_many_arguments)]
fn plano_com(
    max: i128,
    var: &str,
    body: &[Stmt],
    v: &Visita,
    checked: &Checked,
    pure: &HashSet<String>,
    tipo: &dyn Fn(&str) -> Option<Type>,
    exige_ganho: bool,
) -> Option<Plano> {
    // Só laços de dentro (sem outro laço no corpo): assim cada comando roda
    // no máximo uma vez por volta, e o código não dobra de tamanho a cada
    // nível de laços.
    if v.tem_laco || v.atribuidas.contains(var) {
        return None;
    }
    let invariante = |e: &Expr| invariante(e, var, &v.atribuidas, tipo);

    // Listas cujo cabeçalho pode mudar durante o laço não entram: append e
    // pop mudam o tamanho e podem mudar os itens de lugar. Duas variáveis
    // podem ser a mesma lista, mas só se forem do mesmo tipo; então um append
    // numa list[int] tira todas as list[int] do plano. Uma função do usuário
    // que não é pura pode fazer append em qualquer lista que receber.
    let mut tipos_mudados: HashSet<Type> = HashSet::new();
    for obj in &v.metodos {
        tipos_mudados.insert(checked.expr_types[obj.id].clone());
    }
    let chama_impura = v.chamadas.iter().any(|id| {
        checked
            .call_targets
            .get(id)
            .is_some_and(|f| !pure.contains(f))
    });

    let mut acessos: Vec<Acesso> = Vec::new();
    if !chama_impura {
        for (lista, idx) in &v.indices {
            if v.atribuidas.contains(lista) {
                continue;
            }
            let Some(t @ Type::List(_)) = tipo(lista) else {
                continue;
            };
            if tipos_mudados.contains(&t) {
                continue;
            }
            let indice = match idx {
                Some(i) => i,
                None => continue,
            };
            let ind = match forma_indice(indice, var, max, &invariante) {
                Some(x) => x,
                None => continue,
            };
            if let Indice::Faixa(lo, _) = ind
                && lo < 0
            {
                continue;
            }
            let chave = format!("{}[{}]", lista, chave(indice));
            if !acessos.iter().any(|a| a.chave == chave) {
                acessos.push(Acesso {
                    lista: lista.clone(),
                    indice: ind,
                    chave,
                });
            }
        }
    }

    // Acumuladores: toda atribuição à variável no corpo é `x += conta` ou
    // `x -= conta`, com a conta entre dois números conhecidos.
    let mut acumula = Vec::new();
    for (nome, somas) in &v.somas {
        if nome == var || v.outras.contains(nome) || tipo(nome) != Some(Type::I64) {
            continue;
        }
        let (mut lo, mut hi) = (0i128, 0i128);
        let mut ok = true;
        for (menos, e) in somas {
            match faixa(e, var, max) {
                Some((a, b)) => {
                    let (a, b) = if *menos {
                        (-b, a.wrapping_neg())
                    } else {
                        (a, b)
                    };
                    lo += a.min(0);
                    hi += b.max(0);
                }
                None => ok = false,
            }
        }
        // limite folgado: contador * soma por volta cabe em i128 com sobra
        if ok && lo >= -(1 << 62) && hi <= (1 << 62) {
            acumula.push((nome.clone(), lo, hi));
        }
    }

    // Reservas: `lista.append(x)` como comando solto no corpo (fora de if),
    // num corpo sem break, continue nem return. Então cada volta faz
    // exatamente aqueles appends, e o laço inteiro, voltas * appends: é o
    // espaço que a lista ia ocupar de qualquer jeito. Nenhum outro append ou
    // pop pode mexer numa lista do mesmo tipo (podia ser a mesma lista).
    let mut reservas: Vec<(String, i64)> = Vec::new();
    if !chama_impura && !v.sai {
        for s in body {
            if let StmtKind::Expr(e) = &s.kind
                && let ExprKind::Method(obj, nome, _) = &e.kind
                && nome == "append"
                && let ExprKind::Var(l) = &obj.kind
            {
                match reservas.iter_mut().find(|(n, _)| n == l) {
                    Some(r) => r.1 += 1,
                    None => reservas.push((l.clone(), 1)),
                }
            }
        }
        reservas.retain(|(l, k)| {
            let Some(t @ Type::List(_)) = tipo(l) else {
                return false;
            };
            let mesmos: Vec<&Expr> = v
                .metodos
                .iter()
                .filter(|o| checked.expr_types[o.id] == t)
                .collect();
            !v.atribuidas.contains(l)
                && mesmos.len() == *k as usize
                && mesmos
                    .iter()
                    .all(|o| matches!(&o.kind, ExprKind::Var(n) if n == l))
        });
    }

    if exige_ganho
        && acessos.is_empty()
        && acumula.is_empty()
        && reservas.is_empty()
        && !v.conta_com_contador(var, max)
    {
        return None;
    }
    Some(Plano {
        contador_max: max,
        acessos,
        acumula,
        reservas,
    })
}

/// Um `while` que é um contador: `while v < fim:` (ou `<=`) com o corpo
/// terminando em `v += passo`, sendo fim e passo contas que o corpo não muda.
pub struct ContadorWhile {
    pub var: String,
    pub menor_igual: bool,
    pub fim: Expr,
    pub passo: Expr,
}

/// O while tem a forma de contador? O resto do corpo (sem o `v += passo`)
/// não pode mudar v, ter continue (que pularia o passo) nem outro laço.
pub fn contador_while(
    cond: &Expr,
    body: &[Stmt],
    tipo: &dyn Fn(&str) -> Option<Type>,
) -> Option<ContadorWhile> {
    let ExprKind::Binary(op @ (BinOp::Lt | BinOp::Le), l, fim) = &cond.kind else {
        return None;
    };
    let ExprKind::Var(var) = &l.kind else {
        return None;
    };
    if tipo(var) != Some(Type::I64) {
        return None;
    }
    let (ultimo, resto) = body.split_last()?;
    let StmtKind::Assign { name, value, .. } = &ultimo.kind else {
        return None;
    };
    let ExprKind::Binary(BinOp::Add, x, passo) = &value.kind else {
        return None;
    };
    if name != var || !matches!(&x.kind, ExprKind::Var(n) if n == var) {
        return None;
    }
    let mut v = Visita::default();
    v.bloco(resto);
    if v.tem_laco || v.continua || v.atribuidas.contains(var) {
        return None;
    }
    if !invariante(fim, var, &v.atribuidas, tipo) || !invariante(passo, var, &v.atribuidas, tipo) {
        return None;
    }
    Some(ContadorWhile {
        var: var.clone(),
        menor_igual: *op == BinOp::Le,
        fim: (**fim).clone(),
        passo: (**passo).clone(),
    })
}

/// Entre que números fica o resultado desta conta com int, na cópia rápida
/// (onde o contador `var` está em [0, max])? None se não dá para saber, ou
/// se algum pedaço da conta pode estourar.
pub fn faixa(e: &Expr, var: &str, max: i128) -> Option<(i128, i128)> {
    use BinOp::*;
    let cabe =
        |(a, b): (i128, i128)| (a >= i64::MIN as i128 && b <= i64::MAX as i128).then_some((a, b));
    match &e.kind {
        ExprKind::Int(k) => Some((*k as i128, *k as i128)),
        ExprKind::Var(n) if n == var => Some((0, max)),
        ExprKind::Unary(UnOp::Neg, x) => {
            let (a, b) = faixa(x, var, max)?;
            cabe((-b, -a))
        }
        ExprKind::Binary(op, l, r) => {
            let (a, b) = faixa(l, var, max)?;
            match op {
                Add | Sub | Mul => {
                    let (c, d) = faixa(r, var, max)?;
                    match op {
                        Add => cabe((a + c, b + d)),
                        Sub => cabe((a - d, b - c)),
                        _ => {
                            let p = [a * c, a * d, b * c, b * d];
                            cabe((*p.iter().min()?, *p.iter().max()?))
                        }
                    }
                }
                // resto por um número fixo (nem 0 nem -1): menor que ele
                Rem => {
                    let ExprKind::Int(k) = r.kind else {
                        return None;
                    };
                    if k == 0 || k == -1 {
                        return None;
                    }
                    let m = (k as i128).abs() - 1;
                    if a >= 0 {
                        Some((0, m.min(b)))
                    } else if b <= 0 {
                        Some(((-m).max(a), 0))
                    } else {
                        Some((-m, m))
                    }
                }
                // divisão por um número fixo positivo: corta as casas
                Div => {
                    let ExprKind::Int(k) = r.kind else {
                        return None;
                    };
                    if k <= 0 {
                        return None;
                    }
                    Some((a / k as i128, b / k as i128))
                }
                FloorDiv => {
                    let ExprKind::Int(k) = r.kind else {
                        return None;
                    };
                    if k <= 0 {
                        return None;
                    }
                    Some((a.div_euclid(k as i128), b.div_euclid(k as i128)))
                }
                // & com um número fixo que não é negativo: entre 0 e ele
                BitAnd => {
                    let ExprKind::Int(k) = r.kind else {
                        return None;
                    };
                    if k < 0 {
                        return None;
                    }
                    let k = k as i128;
                    Some((0, if a >= 0 { k.min(b) } else { k }))
                }
                Shr => {
                    let ExprKind::Int(k) = r.kind else {
                        return None;
                    };
                    if !(0..64).contains(&k) {
                        return None;
                    }
                    Some((a >> k, b >> k))
                }
                Shl => {
                    let ExprKind::Int(k) = r.kind else {
                        return None;
                    };
                    if !(0..63).contains(&k) {
                        return None;
                    }
                    cabe((a << k, b << k))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// O índice tem uma forma que dá para conferir antes do laço?
fn forma_indice(
    e: &Expr,
    var: &str,
    max: i128,
    invariante: &dyn Fn(&Expr) -> bool,
) -> Option<Indice> {
    let eh_var = |x: &Expr| matches!(&x.kind, ExprKind::Var(n) if n == var);
    match &e.kind {
        _ if eh_var(e) => Some(Indice::Contador {
            base: None,
            menos: false,
        }),
        ExprKind::Binary(BinOp::Add, l, r) if eh_var(l) && invariante(r) => {
            Some(Indice::Contador {
                base: Some((**r).clone()),
                menos: false,
            })
        }
        ExprKind::Binary(BinOp::Add, l, r) if eh_var(r) && invariante(l) => {
            Some(Indice::Contador {
                base: Some((**l).clone()),
                menos: false,
            })
        }
        ExprKind::Binary(BinOp::Sub, l, r) if eh_var(l) && invariante(r) => {
            Some(Indice::Contador {
                base: Some((**r).clone()),
                menos: true,
            })
        }
        _ => faixa(e, var, max).map(|(a, b)| Indice::Faixa(a, b)),
    }
}

/// Conta com int que não muda durante o laço: números fixos e variáveis int
/// que o corpo não muda, com + - *. Antes do laço ela é calculada sem parar
/// o programa se estourar (aí só não se usa a cópia rápida).
fn invariante(
    e: &Expr,
    var: &str,
    atribuidas: &HashSet<String>,
    tipo: &dyn Fn(&str) -> Option<Type>,
) -> bool {
    match &e.kind {
        ExprKind::Int(_) => true,
        ExprKind::Var(n) => n != var && !atribuidas.contains(n) && tipo(n) == Some(Type::I64),
        ExprKind::Unary(UnOp::Neg, x) => invariante(x, var, atribuidas, tipo),
        ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul, l, r) => {
            invariante(l, var, atribuidas, tipo) && invariante(r, var, atribuidas, tipo)
        }
        _ => false,
    }
}

/// Texto que identifica uma expressão pela forma, sem a posição no arquivo.
/// Só precisa ser exato para as expressões que `forma_indice` aceita.
pub fn chave(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(k) => k.to_string(),
        ExprKind::Var(n) => n.clone(),
        ExprKind::Unary(op, x) => format!("({:?} {})", op, chave(x)),
        ExprKind::Binary(op, l, r) => format!("({:?} {} {})", op, chave(l), chave(r)),
        _ => format!("#{}", e.id),
    }
}

/// O que o corpo do laço faz, recolhido numa passada.
#[derive(Default)]
struct Visita {
    tem_laco: bool,
    /// tem continue
    continua: bool,
    /// tem break, continue ou return
    sai: bool,
    /// variáveis que recebem valor (=, +=, padrões do match)
    atribuidas: HashSet<String>,
    /// para cada variável, as atribuições `x += e` (false) e `x -= e` (true)
    somas: HashMap<String, Vec<(bool, Expr)>>,
    /// variáveis que recebem valor de outro jeito
    outras: HashSet<String>,
    /// `lista[indice]` lidos ou gravados, com lista sendo uma variável
    indices: Vec<(String, Option<Expr>)>,
    /// objetos de .append() e .pop()
    metodos: Vec<Expr>,
    /// ids das chamadas de função
    chamadas: Vec<usize>,
    /// alguma conta com o contador que a cópia rápida faria sem conferir
    contas: Vec<Expr>,
}

impl Visita {
    fn conta_com_contador(&self, var: &str, max: i128) -> bool {
        self.contas.iter().any(|e| faixa(e, var, max).is_some())
    }

    fn bloco(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.cmd(s);
        }
    }

    fn cmd(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Assign { name, value, .. } => {
                self.atribuidas.insert(name.clone());
                match &value.kind {
                    ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), l, r) if matches!(&l.kind, ExprKind::Var(n) if n == name) =>
                    {
                        self.somas
                            .entry(name.clone())
                            .or_default()
                            .push((*op == BinOp::Sub, (**r).clone()));
                        self.expr(r);
                    }
                    _ => {
                        self.outras.insert(name.clone());
                        self.expr(value);
                    }
                }
            }
            StmtKind::Expr(e) => self.expr(e),
            StmtKind::IndexAssign {
                target,
                index,
                value,
                ..
            } => {
                if let ExprKind::Var(n) = &target.kind {
                    self.indices.push((n.clone(), Some(index.clone())));
                }
                self.expr(target);
                self.expr(index);
                self.expr(value);
            }
            StmtKind::FieldAssign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            StmtKind::Match { value, cases } => {
                self.expr(value);
                for c in cases {
                    for p in &c.pats {
                        if let Pattern::Variant { binds, .. } = p {
                            for b in binds {
                                self.atribuidas.insert(b.clone());
                                self.outras.insert(b.clone());
                            }
                        }
                    }
                    self.bloco(&c.body);
                }
            }
            StmtKind::If {
                branches,
                else_body,
            } => {
                for (c, b) in branches {
                    self.expr(c);
                    self.bloco(b);
                }
                if let Some(b) = else_body {
                    self.bloco(b);
                }
            }
            StmtKind::While { .. } | StmtKind::For { .. } => self.tem_laco = true,
            StmtKind::Return(Some(e)) => {
                self.sai = true;
                self.expr(e)
            }
            StmtKind::Continue => {
                self.continua = true;
                self.sai = true;
            }
            StmtKind::Return(None) | StmtKind::Break => self.sai = true,
            StmtKind::Pass => {}
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Call(_, args) => {
                self.chamadas.push(e.id);
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::List(items) => items.iter().for_each(|x| self.expr(x)),
            ExprKind::Dict(pairs) => {
                for (k, v) in pairs {
                    self.expr(k);
                    self.expr(v);
                }
            }
            ExprKind::Method(obj, name, args) => {
                if name == "append" || name == "pop" {
                    self.metodos.push((**obj).clone());
                }
                self.expr(obj);
                args.iter().for_each(|x| self.expr(x));
            }
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) => self.expr(x),
            ExprKind::Binary(op, l, r) => {
                if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl) {
                    self.contas.push(e.clone());
                }
                self.expr(l);
                self.expr(r);
            }
            ExprKind::Index(v, i) => {
                if let ExprKind::Var(n) = &v.kind {
                    self.indices.push((n.clone(), Some((**i).clone())));
                }
                self.expr(v);
                self.expr(i);
            }
            ExprKind::Slice(v, a, b) => {
                self.expr(v);
                for x in [a, b].into_iter().flatten() {
                    self.expr(x);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Var(_) => {}
        }
    }
}
