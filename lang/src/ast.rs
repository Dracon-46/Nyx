//! Árvore do programa (AST): a estrutura que o parser monta a partir dos tokens.
//! Cada expressão tem um `id` único; o verificador guarda o tipo de cada uma
//! numa tabela indexada por esse id.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    I64,
    F64,
    Bool,
    Str,
    Unit,
    /// list[T]. O Box guarda o tipo dos elementos em outro lugar da memória:
    /// sem ele, um tipo que contém um tipo teria tamanho infinito.
    List(Box<Type>),
    /// Uma struct ou enum do programa, pelo nome: `Ponto`, `Token`.
    Named(String),
    /// dict[K, V]: chaves do tipo K (int ou str), valores do tipo V.
    Dict(Box<Type>, Box<Type>),
}

impl Type {
    pub fn list_of(elem: Type) -> Type {
        Type::List(Box::new(elem))
    }

    /// Tipo dos elementos, se for uma lista.
    pub fn elem(&self) -> Option<&Type> {
        match self {
            Type::List(e) => Some(e),
            _ => None,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Type::I64 => write!(f, "int"),
            Type::F64 => write!(f, "float"),
            Type::Bool => write!(f, "bool"),
            Type::Str => write!(f, "str"),
            Type::Unit => write!(f, "()"),
            Type::List(e) => write!(f, "list[{}]", e),
            Type::Named(name) => write!(f, "{}", name),
            Type::Dict(k, v) => write!(f, "dict[{}, {}]", k, v),
        }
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
    In,    // x in coleção
    NotIn, // x not in coleção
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
    /// [a, b, c]
    List(Vec<Expr>),
    /// valor.metodo(argumentos), ex.: lista.append(x)
    Method(Box<Expr>, String, Vec<Expr>),
    /// valor.campo, ex.: ponto.x
    Field(Box<Expr>, String),
    /// {chave: valor, ...}
    Dict(Vec<(Expr, Expr)>),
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
    /// lista[i] = valor, ou lista[i] += valor (op guarda o +)
    IndexAssign {
        target: Expr,
        index: Expr,
        op: Option<BinOp>,
        value: Expr,
    },
    /// ponto.x = valor, ou ponto.x += valor
    FieldAssign {
        target: Expr,
        field: String,
        op: Option<BinOp>,
        value: Expr,
    },
    /// match valor: e os `case`, testados em ordem
    Match {
        value: Expr,
        cases: Vec<Case>,
    },
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    /// for var in iter: corpo. `iter` é uma lista, texto, dicionário ou
    /// range(...) (que não cria lista: vira um contador).
    For {
        var: String,
        iter: Expr,
        body: Vec<Stmt>,
    },
    /// pass: não faz nada (para blocos que precisam de algum comando)
    Pass,
    Return(Option<Expr>),
    Break,
    Continue,
}

/// case A | B: corpo
#[derive(Debug, Clone)]
pub struct Case {
    pub pats: Vec<Pattern>,
    pub body: Vec<Stmt>,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    /// `_`: qualquer valor
    Any,
    Int(i64),
    Str(String),
    Bool(bool),
    /// Token.Numero(v): a variante, e um nome para cada campo (`_` ignora)
    Variant {
        enum_name: String,
        variant: String,
        binds: Vec<String>,
    },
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

/// struct Ponto:
///     x: int
///     y: int
#[derive(Debug, Clone)]
pub struct StructDef {
    pub name: String,
    pub fields: Vec<(String, Type)>,
    pub line: usize,
    pub col: usize,
}

/// enum Token:
///     Numero(valor: int)
///     Mais
#[derive(Debug, Clone)]
pub struct EnumDef {
    pub name: String,
    /// variantes: nome e campos (vazio para as que não guardam nada)
    pub variants: Vec<(String, Vec<(String, Type)>)>,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub structs: Vec<StructDef>,
    pub enums: Vec<EnumDef>,
    pub fns: Vec<FnDef>,
    pub main: Vec<Stmt>,
    /// `import nome` deste arquivo: (nome, linha, coluna). O carregador junta
    /// os arquivos; depois disso a lista não é mais usada.
    pub imports: Vec<(String, usize, usize)>,
    pub expr_count: usize,
}
