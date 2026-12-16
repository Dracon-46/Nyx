//! Árvore do programa (AST): a estrutura que o parser monta a partir dos tokens.
//! Cada expressão tem um `id` único; o verificador guarda o tipo de cada uma
//! numa tabela indexada por esse id.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    I64,
    F64,
    Bool,
    Str,
    Unit,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let s = match self {
            Type::I64 => "int",
            Type::F64 => "float",
            Type::Bool => "bool",
            Type::Str => "str",
            Type::Unit => "()",
        };
        write!(f, "{}", s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,      // /    int: corta as casas (7 / 2 = 3); float: divide normal
    Rem,      // %    resto que acompanha o / (-7 % 2 = -1)
    Pow,      // **
    FloorDiv, // //   arredonda para baixo (-7 // 2 = -4)
    FloatDiv, // ///  sempre float (7 /// 2 = 3.5)
    BitAnd,   // &
    BitOr,    // |
    BitXor,   // ^
    Shl,      // <<
    Shr,      // >>
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot, // ~
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Var(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// texto[i]
    Index(Box<Expr>, Box<Expr>),
    /// texto[inicio:fim]; cada lado pode faltar (texto[:3], texto[2:])
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub id: usize,
    pub kind: ExprKind,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Assign {
        name: String,
        ty: Option<Type>,
        value: Expr,
    },
    Expr(Expr),
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Break,
    Continue,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct FnDef {
    pub name: String,
    /// Parâmetros: nome e tipo. Sem tipo (None), a função é genérica: o
    /// verificador gera uma cópia para cada combinação de tipos usada nas chamadas.
    pub params: Vec<(String, Option<Type>)>,
    pub ret: Option<Type>,
    pub body: Vec<Stmt>,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub fns: Vec<FnDef>,
    pub main: Vec<Stmt>,
    pub expr_count: usize,
}
