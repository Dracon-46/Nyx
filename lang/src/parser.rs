//! Parser: monta a árvore do programa (AST) a partir dos tokens.
//!
//! Precedência, da mais fraca para a mais forte:
//!   or < and < not < comparação < + - < * / % < - unário < chamada/primário

use crate::ast::*;
use crate::error::CompileError;
use crate::lexer::{Tok, Token};

pub fn parse(tokens: Vec<Token>) -> Result<Program, CompileError> {
    let mut p = Parser { toks: tokens, pos: 0, next_id: 0 };
    p.program()
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    next_id: usize,
}

type PResult<T> = Result<T, CompileError>;

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }

    fn here(&self) -> (usize, usize) {
        let t = &self.toks[self.pos];
        (t.line, t.col)
    }

    fn advance(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn check(&self, t: &Tok) -> bool {
        std::mem::discriminant(self.peek()) == std::mem::discriminant(t)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.check(t) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn err_here(&self, msg: impl Into<String>) -> CompileError {
        let (l, c) = self.here();
        CompileError::new(l, c, msg)
    }

    fn expect(&mut self, t: &Tok, what: &str) -> PResult<Token> {
        if self.check(t) {
            Ok(self.advance())
        } else {
            Err(self.err_here(format!("esperava {}, encontrei {}", what, describe(self.peek()))))
        }
    }

    fn new_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek(), Tok::Newline | Tok::Semi) {
            self.advance();
        }
    }

    // ---------- programa e funções ----------

    fn program(&mut self) -> PResult<Program> {
        let mut fns = Vec::new();
        let mut main = Vec::new();
        self.skip_separators();
        while !self.check(&Tok::Eof) {
            if self.check(&Tok::Func) {
                fns.push(self.fn_def()?);
            } else if self.check(&Tok::Indent) {
                return Err(self.err_here("indentação inesperada"));
            } else {
                main.push(self.stmt()?);
            }
            self.skip_separators();
        }
        Ok(Program { fns, main, expr_count: self.next_id })
    }

    fn fn_def(&mut self) -> PResult<FnDef> {
        let start = self.advance(); // func
        let name = self.ident("o nome da função")?;
        self.expect(&Tok::LParen, "'('")?;
        let mut params = Vec::new();
        if !self.check(&Tok::RParen) {
            loop {
                let pname = self.ident("o nome do parâmetro")?;
                self.expect(&Tok::Colon, "':' e um tipo depois do nome do parâmetro (ex.: x: int)")?;
                let ty = self.type_name()?;
                params.push((pname, ty));
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        self.expect(&Tok::RParen, "')'")?;
        let ret = if self.eat(&Tok::Arrow) { Some(self.type_name()?) } else { None };
        let body = self.block()?;
        Ok(FnDef { name, params, ret, body, line: start.line, col: start.col })
    }

    fn ident(&mut self, what: &str) -> PResult<String> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                self.advance();
                Ok(s)
            }
            other => Err(self.err_here(format!("esperava {}, encontrei {}", what, describe(&other)))),
        }
    }

    fn type_name(&mut self) -> PResult<Type> {
        let (l, c) = self.here();
        let name = self.ident("um tipo")?;
        match name.as_str() {
            "int" => Ok(Type::I64),
            "float" => Ok(Type::F64),
            "bool" => Ok(Type::Bool),
            "str" => Ok(Type::Str),
            _ => Err(CompileError::new(l, c, format!("tipo desconhecido '{}'", name))),
        }
    }

    // ---------- blocos ----------

    /// Um bloco começa com ':' (indentação) ou '{' (chaves).
    fn block(&mut self) -> PResult<Vec<Stmt>> {
        if self.eat(&Tok::Colon) {
            self.expect(&Tok::Newline, "uma quebra de linha depois de ':'")?;
            self.expect(&Tok::Indent, "um bloco indentado")?;
            let mut body = Vec::new();
            self.skip_separators();
            while !self.check(&Tok::Dedent) && !self.check(&Tok::Eof) {
                body.push(self.stmt()?);
                self.skip_separators();
            }
            self.expect(&Tok::Dedent, "o fim do bloco")?;
            Ok(body)
        } else if self.eat(&Tok::LBrace) {
            let mut body = Vec::new();
            self.skip_separators();
            while !self.check(&Tok::RBrace) {
                if self.check(&Tok::Eof) {
                    return Err(self.err_here("esperava '}'"));
                }
                if self.check(&Tok::Func) {
                    return Err(self.err_here("funções só podem ser definidas no nível de fora, não dentro de blocos"));
                }
                body.push(self.stmt()?);
                self.skip_separators();
            }
            self.advance(); // }
            Ok(body)
        } else {
            Err(self.err_here(format!("esperava ':' ou '{{' para abrir um bloco, encontrei {}", describe(self.peek()))))
        }
    }

    /// Depois de um bloco com chaves, `else`/`elif` podem vir na linha seguinte.
    fn peek_else_like(&mut self) -> bool {
        if matches!(self.peek(), Tok::Elif | Tok::Else) {
            return true;
        }
        if self.check(&Tok::Newline) && matches!(self.peek_at(1), Tok::Elif | Tok::Else) {
            let prev = &self.toks[self.pos.saturating_sub(1)].tok;
            if matches!(prev, Tok::RBrace) {
                self.advance();
                return true;
            }
        }
        false
    }

    // ---------- comandos ----------

    fn stmt(&mut self) -> PResult<Stmt> {
        let (line, col) = self.here();
        let kind = match self.peek().clone() {
            Tok::Func => return Err(self.err_here("funções só podem ser definidas no nível de fora, não dentro de blocos")),
            Tok::Return => {
                self.advance();
                if matches!(self.peek(), Tok::Newline | Tok::Semi | Tok::RBrace | Tok::Dedent | Tok::Eof) {
                    StmtKind::Return(None)
                } else {
                    StmtKind::Return(Some(self.expr()?))
                }
            }
            Tok::Break => {
                self.advance();
                StmtKind::Break
            }
            Tok::Continue => {
                self.advance();
                StmtKind::Continue
            }
            Tok::If => return self.if_stmt(),
            Tok::While => {
                self.advance();
                let cond = self.expr()?;
                let body = self.block()?;
                return Ok(Stmt { kind: StmtKind::While { cond, body }, line, col });
            }
            Tok::Ident(name) if matches!(self.peek_at(1), Tok::Assign | Tok::Colon) => {
                self.advance();
                let ty = if self.eat(&Tok::Colon) { Some(self.type_name()?) } else { None };
                self.expect(&Tok::Assign, "'='")?;
                let value = self.expr()?;
                StmtKind::Assign { name, ty, value }
            }
            _ => StmtKind::Expr(self.expr()?),
        };
        self.end_of_stmt()?;
        Ok(Stmt { kind, line, col })
    }

    fn end_of_stmt(&mut self) -> PResult<()> {
        match self.peek() {
            Tok::Newline | Tok::Semi => {
                self.advance();
                Ok(())
            }
            Tok::RBrace | Tok::Dedent | Tok::Eof => Ok(()),
            other => Err(self.err_here(format!("esperava o fim da linha, encontrei {}", describe(other)))),
        }
    }

    fn if_stmt(&mut self) -> PResult<Stmt> {
        let (line, col) = self.here();
        self.advance(); // if
        let mut branches = Vec::new();
        let cond = self.expr()?;
        let body = self.block()?;
        branches.push((cond, body));
        let mut else_body = None;
        while self.peek_else_like() {
            if self.eat(&Tok::Elif) {
                let c = self.expr()?;
                let b = self.block()?;
                branches.push((c, b));
            } else {
                self.advance(); // else
                else_body = Some(self.block()?);
                break;
            }
        }
        Ok(Stmt { kind: StmtKind::If { branches, else_body }, line, col })
    }

    // ---------- expressões ----------

    fn expr(&mut self) -> PResult<Expr> {
        self.or_expr()
    }

    fn mk(&mut self, kind: ExprKind, line: usize, col: usize) -> Expr {
        Expr { id: self.new_id(), kind, line, col }
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut left = self.and_expr()?;
        while self.check(&Tok::Or) {
            let t = self.advance();
            let right = self.and_expr()?;
            left = self.mk(ExprKind::Binary(BinOp::Or, Box::new(left), Box::new(right)), t.line, t.col);
        }
        Ok(left)
    }

    fn and_expr(&mut self) -> PResult<Expr> {
        let mut left = self.not_expr()?;
        while self.check(&Tok::And) {
            let t = self.advance();
            let right = self.not_expr()?;
            left = self.mk(ExprKind::Binary(BinOp::And, Box::new(left), Box::new(right)), t.line, t.col);
        }
        Ok(left)
    }

    fn not_expr(&mut self) -> PResult<Expr> {
        if self.check(&Tok::Not) {
            let t = self.advance();
            let e = self.not_expr()?;
            return Ok(self.mk(ExprKind::Unary(UnOp::Not, Box::new(e)), t.line, t.col));
        }
        self.cmp_expr()
    }

    fn cmp_expr(&mut self) -> PResult<Expr> {
        let left = self.add_expr()?;
        let op = match self.peek() {
            Tok::EqEq => BinOp::Eq,
            Tok::NotEq => BinOp::Ne,
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            _ => return Ok(left),
        };
        let t = self.advance();
        let right = self.add_expr()?;
        if matches!(self.peek(), Tok::EqEq | Tok::NotEq | Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge) {
            return Err(self.err_here("comparações encadeadas não são aceitas; use 'and'"));
        }
        Ok(self.mk(ExprKind::Binary(op, Box::new(left), Box::new(right)), t.line, t.col))
    }

    fn add_expr(&mut self) -> PResult<Expr> {
        let mut left = self.mul_expr()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => return Ok(left),
            };
            let t = self.advance();
            let right = self.mul_expr()?;
            left = self.mk(ExprKind::Binary(op, Box::new(left), Box::new(right)), t.line, t.col);
        }
    }

    fn mul_expr(&mut self) -> PResult<Expr> {
        let mut left = self.unary_expr()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Rem,
                _ => return Ok(left),
            };
            let t = self.advance();
            let right = self.unary_expr()?;
            left = self.mk(ExprKind::Binary(op, Box::new(left), Box::new(right)), t.line, t.col);
        }
    }

    fn unary_expr(&mut self) -> PResult<Expr> {
        if self.check(&Tok::Minus) {
            let t = self.advance();
            let e = self.unary_expr()?;
            return Ok(self.mk(ExprKind::Unary(UnOp::Neg, Box::new(e)), t.line, t.col));
        }
        self.primary()
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.advance();
        let (line, col) = (t.line, t.col);
        let kind = match t.tok {
            Tok::Int(v) => ExprKind::Int(v),
            Tok::Float(v) => ExprKind::Float(v),
            Tok::True => ExprKind::Bool(true),
            Tok::False => ExprKind::Bool(false),
            Tok::Str(s) => ExprKind::Str(s),
            Tok::LParen => {
                let e = self.expr()?;
                self.expect(&Tok::RParen, "')'")?;
                return Ok(e);
            }
            Tok::Ident(name) => {
                if self.eat(&Tok::LParen) {
                    let mut args = Vec::new();
                    if !self.check(&Tok::RParen) {
                        loop {
                            args.push(self.expr()?);
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(&Tok::RParen, "')'")?;
                    ExprKind::Call(name, args)
                } else {
                    ExprKind::Var(name)
                }
            }
            other => {
                return Err(CompileError::new(line, col, format!("esperava uma expressão, encontrei {}", describe(&other))))
            }
        };
        Ok(self.mk(kind, line, col))
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(v) => format!("o número {}", v),
        Tok::Float(v) => format!("o número {}", v),
        Tok::Str(_) => "um texto".into(),
        Tok::Ident(s) => format!("'{}'", s),
        Tok::Newline => "o fim da linha".into(),
        Tok::Indent => "uma indentação".into(),
        Tok::Dedent => "o fim do bloco".into(),
        Tok::Eof => "o fim do arquivo".into(),
        other => format!("'{}'", symbol_text(other)),
    }
}

fn symbol_text(t: &Tok) -> &'static str {
    match t {
        Tok::Func => "func",
        Tok::Return => "return",
        Tok::If => "if",
        Tok::Elif => "elif",
        Tok::Else => "else",
        Tok::While => "while",
        Tok::Break => "break",
        Tok::Continue => "continue",
        Tok::True => "true",
        Tok::False => "false",
        Tok::And => "and",
        Tok::Or => "or",
        Tok::Not => "not",
        Tok::Plus => "+",
        Tok::Minus => "-",
        Tok::Star => "*",
        Tok::Slash => "/",
        Tok::Percent => "%",
        Tok::EqEq => "==",
        Tok::NotEq => "!=",
        Tok::Lt => "<",
        Tok::Le => "<=",
        Tok::Gt => ">",
        Tok::Ge => ">=",
        Tok::Assign => "=",
        Tok::Colon => ":",
        Tok::Comma => ",",
        Tok::Semi => ";",
        Tok::Arrow => "->",
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        _ => "?",
    }
}
