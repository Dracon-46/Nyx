//! Parser: monta a árvore do programa (AST) a partir dos tokens.
//!
//! Precedência, da mais fraca para a mais forte:
//!   or < and < not < comparação < | < ^ < & < << >> < + - < * / // /// %
//!   < - ~ (unários) < ** < [ ] e . (índice, pedaço, campo, método)
//!   < chamada/primário

use crate::ast::*;
use crate::error::CompileError;
use crate::lexer::{Tok, Token};

/// `first_id`: o id da primeira expressão. Com vários arquivos, cada um
/// continua a numeração do anterior, para os ids não se repetirem.
pub fn parse(tokens: Vec<Token>, first_id: usize) -> Result<Program, CompileError> {
    let mut p = Parser {
        toks: tokens,
        pos: 0,
        next_id: first_id,
        aninhado: 0,
        altura: Vec::new(),
        funda: None,
    };
    p.program()
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    next_id: usize,
    /// Quantas expressões estão abertas uma dentro da outra agora
    /// (parênteses, argumentos, índices...).
    aninhado: usize,
    /// Altura de cada expressão já criada, pelo id: contas em cadeia
    /// (a + b + c + ...) e sinais (- - x) formam árvores fundas.
    altura: Vec<u32>,
    /// Onde uma expressão passou de ALTURA_MAX (o erro sai no fim dela).
    funda: Option<(usize, usize)>,
}

/// Limites para expressões: o checker e o codegen percorrem a árvore com
/// recursão, e uma expressão funda demais acabaria com a pilha do compilador
/// (que roda com 1 GB, veja main.rs). Programas de verdade ficam muito longe
/// disso; passar daqui é erro com mensagem, nunca o compilador quebrando.
const ANINHADO_MAX: usize = 5_000;
const ALTURA_MAX: u32 = 100_000;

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
            Err(self.err_here(format!(
                "esperava {}, encontrei {}",
                what,
                describe(self.peek())
            )))
        }
    }

    fn new_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Dentro de um dicionário, as quebras de linha não separam comandos.
    fn skip_newlines(&mut self) {
        while self.check(&Tok::Newline) {
            self.advance();
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek(), Tok::Newline | Tok::Semi) {
            self.advance();
        }
    }

    // ---------- programa e funções ----------

    fn program(&mut self) -> PResult<Program> {
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut imports = Vec::new();
        let mut fns = Vec::new();
        let mut main = Vec::new();
        self.skip_separators();
        while !self.check(&Tok::Eof) {
            if self.check(&Tok::Import) {
                let t = self.advance();
                // import lexer, ou import pasta.lexer (pasta/lexer.nyx)
                let mut name = self.ident("o nome do arquivo a importar (ex.: import lexer)")?;
                while self.eat(&Tok::Dot) {
                    name.push('.');
                    name.push_str(&self.ident("o nome depois de '.'")?);
                }
                self.end_of_stmt()?;
                imports.push((name, t.line, t.col));
            } else if self.check(&Tok::Struct) {
                structs.push(self.struct_def()?);
            } else if self.check(&Tok::Enum) {
                enums.push(self.enum_def()?);
            } else if self.check(&Tok::Func) {
                fns.push(self.fn_def()?);
            } else if self.check(&Tok::Indent) {
                return Err(self.err_here("indentação inesperada"));
            } else {
                main.push(self.stmt()?);
            }
            self.skip_separators();
        }
        Ok(Program {
            structs,
            enums,
            fns,
            main,
            imports,
            expr_count: self.next_id,
        })
    }

    fn fn_def(&mut self) -> PResult<FnDef> {
        let start = self.advance(); // func
        let name = self.ident("o nome da função")?;
        self.expect(&Tok::LParen, "'('")?;
        let mut params = Vec::new();
        if !self.check(&Tok::RParen) {
            loop {
                let pname = self.ident("o nome do parâmetro")?;
                // `x: int` declara o tipo; só `x` deixa o tipo para cada chamada decidir.
                let ty = if self.eat(&Tok::Colon) {
                    Some(self.type_name()?)
                } else {
                    None
                };
                params.push((pname, ty));
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        self.expect(&Tok::RParen, "')'")?;
        let ret = if self.eat(&Tok::Arrow) {
            Some(self.type_name()?)
        } else {
            None
        };
        let body = self.block()?;
        Ok(FnDef {
            name,
            params,
            ret,
            body,
            line: start.line,
            col: start.col,
        })
    }

    /// Abre a lista de itens de uma struct, enum ou match: ':' e um item por
    /// linha indentada, ou '{' com itens separados por ';' ou linha.
    /// Devolve o token que fecha a lista.
    fn open_items(&mut self, what: &str) -> PResult<Tok> {
        if self.eat(&Tok::Colon) {
            self.expect(&Tok::Newline, "uma quebra de linha depois de ':'")?;
            self.expect(&Tok::Indent, what)?;
            Ok(Tok::Dedent)
        } else if self.eat(&Tok::LBrace) {
            Ok(Tok::RBrace)
        } else {
            Err(self.err_here(format!(
                "esperava ':' ou '{{', encontrei {}",
                describe(self.peek())
            )))
        }
    }

    /// Antes de cada item: pula linhas vazias e diz se a lista acabou.
    fn more_items(&mut self, close: &Tok) -> PResult<bool> {
        self.skip_separators();
        if self.check(&Tok::Eof) && *close != Tok::Eof {
            return Err(self.err_here("o bloco não foi fechado"));
        }
        if self.check(close) {
            self.advance();
            return Ok(false);
        }
        Ok(true)
    }

    /// `x: int`, usado nos campos de structs e de variantes.
    fn field(&mut self) -> PResult<(String, Type)> {
        let field = self.ident("o nome de um campo (ex.: x: int)")?;
        self.expect(&Tok::Colon, "':' e o tipo do campo (ex.: x: int)")?;
        Ok((field, self.type_name()?))
    }

    /// struct Nome: e um campo por linha (`x: int`). Também aceita chaves:
    /// struct Ponto { x: int; y: int }
    fn struct_def(&mut self) -> PResult<StructDef> {
        let start = self.advance(); // struct
        let name = self.ident("o nome da struct")?;
        let close = self.open_items("os campos da struct, indentados")?;
        let mut fields = Vec::new();
        while self.more_items(&close)? {
            fields.push(self.field()?);
            self.end_of_stmt()?;
        }
        Ok(StructDef {
            name,
            fields,
            line: start.line,
            col: start.col,
        })
    }

    /// enum Nome: e uma variante por linha: `Mais`, ou `Numero(valor: int)`.
    fn enum_def(&mut self) -> PResult<EnumDef> {
        let start = self.advance(); // enum
        let name = self.ident("o nome do enum")?;
        let close = self.open_items("as variantes do enum, indentadas")?;
        let mut variants = Vec::new();
        while self.more_items(&close)? {
            let v = self.ident("o nome de uma variante")?;
            let mut fields = Vec::new();
            if self.eat(&Tok::LParen) {
                while !self.check(&Tok::RParen) {
                    fields.push(self.field()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "')'")?;
            }
            variants.push((v, fields));
            self.end_of_stmt()?;
        }
        Ok(EnumDef {
            name,
            variants,
            line: start.line,
            col: start.col,
        })
    }

    /// match valor: e os casos, cada um com `case padrões:` e um bloco.
    fn match_stmt(&mut self) -> PResult<StmtKind> {
        self.advance(); // match
        let value = self.expr()?;
        let close = self.open_items("os 'case' do match, indentados")?;
        let mut cases = Vec::new();
        while self.more_items(&close)? {
            let (line, col) = self.here();
            self.expect(&Tok::Case, "'case'")?;
            let mut pats = vec![self.pattern()?];
            while self.eat(&Tok::Pipe) {
                pats.push(self.pattern()?);
            }
            let has_binds = pats
                .iter()
                .any(|p| matches!(p, Pattern::Variant { binds, .. } if !binds.is_empty()));
            if pats.len() > 1 && has_binds {
                return Err(CompileError::new(
                    line,
                    col,
                    "um case com '|' não pode dar nome aos campos; escreva um case para cada variante",
                ));
            }
            let body = self.block()?;
            cases.push(Case {
                pats,
                body,
                line,
                col,
            });
        }
        if cases.is_empty() {
            return Err(self.err_here("o match precisa de pelo menos um 'case'"));
        }
        Ok(StmtKind::Match { value, cases })
    }

    /// Um padrão: `_`, 3, -1, "a", true, Token.Mais, Token.Numero(v).
    fn pattern(&mut self) -> PResult<Pattern> {
        let t = self.advance();
        Ok(match t.tok {
            Tok::Int(v) => Pattern::Int(v),
            Tok::Minus => match self.advance().tok {
                Tok::Int(v) => Pattern::Int(-v),
                _ => {
                    return Err(CompileError::new(
                        t.line,
                        t.col,
                        "esperava um número depois de '-'",
                    ));
                }
            },
            Tok::Str(s) => Pattern::Str(s),
            Tok::True => Pattern::Bool(true),
            Tok::False => Pattern::Bool(false),
            Tok::Ident(name) if name == "_" => Pattern::Any,
            Tok::Ident(enum_name) => {
                self.expect(&Tok::Dot, "'.' e a variante (ex.: Token.Mais)")?;
                let variant = self.ident("o nome da variante")?;
                let mut binds = Vec::new();
                if self.eat(&Tok::LParen) {
                    while !self.check(&Tok::RParen) {
                        binds.push(self.ident("um nome para o campo (ou _)")?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(&Tok::RParen, "')'")?;
                }
                Pattern::Variant {
                    enum_name,
                    variant,
                    binds,
                }
            }
            other => {
                return Err(CompileError::new(
                    t.line,
                    t.col,
                    format!(
                        "esperava um padrão (um número, texto, true/false, _ ou Enum.Variante), encontrei {}",
                        describe(&other)
                    ),
                ));
            }
        })
    }

    fn ident(&mut self, what: &str) -> PResult<String> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                self.advance();
                Ok(s)
            }
            other => {
                Err(self.err_here(format!("esperava {}, encontrei {}", what, describe(&other))))
            }
        }
    }

    fn type_name(&mut self) -> PResult<Type> {
        let name = self.ident("um tipo")?;
        match name.as_str() {
            "int" => Ok(Type::I64),
            "float" => Ok(Type::F64),
            "bool" => Ok(Type::Bool),
            "str" => Ok(Type::Str),
            // list[T], e T pode ser outra lista: list[list[int]]
            "list" => {
                self.expect(
                    &Tok::LBracket,
                    "'[' e o tipo dos elementos (ex.: list[int])",
                )?;
                let elem = self.type_name()?;
                self.expect(&Tok::RBracket, "']'")?;
                Ok(Type::list_of(elem))
            }
            // dict[K, V]
            "dict" => {
                self.expect(
                    &Tok::LBracket,
                    "'[' e os tipos da chave e do valor (ex.: dict[str, int])",
                )?;
                let k = self.type_name()?;
                self.expect(&Tok::Comma, "',' e o tipo do valor (ex.: dict[str, int])")?;
                let v = self.type_name()?;
                self.expect(&Tok::RBracket, "']'")?;
                Ok(Type::Dict(Box::new(k), Box::new(v)))
            }
            // outro nome: uma struct; o verificador confere se ela existe
            _ => Ok(Type::Named(name)),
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
                if matches!(self.peek(), Tok::Func | Tok::Struct | Tok::Enum) {
                    return Err(self.err_here(
                        "funções, structs e enums só podem ser definidos no nível de fora, não dentro de blocos",
                    ));
                }
                body.push(self.stmt()?);
                self.skip_separators();
            }
            self.advance(); // }
            Ok(body)
        } else {
            Err(self.err_here(format!(
                "esperava ':' ou '{{' para abrir um bloco, encontrei {}",
                describe(self.peek())
            )))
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
            Tok::Func | Tok::Struct | Tok::Enum => {
                return Err(self.err_here(
                    "funções, structs e enums só podem ser definidos no nível de fora, não dentro de blocos",
                ));
            }
            Tok::Import => {
                return Err(
                    self.err_here("import só pode aparecer no nível de fora, não dentro de blocos")
                );
            }
            Tok::Match => {
                let kind = self.match_stmt()?;
                return Ok(Stmt { kind, line, col });
            }
            Tok::Return => {
                self.advance();
                if matches!(
                    self.peek(),
                    Tok::Newline | Tok::Semi | Tok::RBrace | Tok::Dedent | Tok::Eof
                ) {
                    StmtKind::Return(None)
                } else {
                    StmtKind::Return(Some(self.expr()?))
                }
            }
            Tok::Break => {
                self.advance();
                StmtKind::Break
            }
            Tok::Pass => {
                self.advance();
                StmtKind::Pass
            }
            Tok::For => {
                self.advance();
                let var = self.ident("o nome da variável do for")?;
                self.expect(&Tok::In, "'in' (ex.: for x in lista:)")?;
                let iter = self.expr()?;
                let body = self.block()?;
                return Ok(Stmt {
                    kind: StmtKind::For { var, iter, body },
                    line,
                    col,
                });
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
                return Ok(Stmt {
                    kind: StmtKind::While { cond, body },
                    line,
                    col,
                });
            }
            Tok::Ident(name) if matches!(self.peek_at(1), Tok::Assign | Tok::Colon) => {
                self.advance();
                let ty = if self.eat(&Tok::Colon) {
                    Some(self.type_name()?)
                } else {
                    None
                };
                self.expect(&Tok::Assign, "'='")?;
                let value = self.expr()?;
                StmtKind::Assign { name, ty, value }
            }
            // x += 1  vira  x = x + 1  (o mesmo para -=, *=, **=, ///= ...)
            Tok::Ident(name) if compound_op(self.peek_at(1)).is_some() => {
                let name_tok = self.advance();
                let op = compound_op(&self.advance().tok).unwrap();
                let right = self.expr()?;
                let left = self.mk(ExprKind::Var(name.clone()), name_tok.line, name_tok.col);
                let value = self.mk(
                    ExprKind::Binary(op, Box::new(left), Box::new(right)),
                    line,
                    col,
                );
                StmtKind::Assign {
                    name,
                    ty: None,
                    value,
                }
            }
            _ => {
                let e = self.expr()?;
                // lista[i] = valor, ponto.x = valor (ou com +=, -=...)
                let op = if self.check(&Tok::Assign) {
                    Some(None)
                } else {
                    compound_op(self.peek()).map(Some)
                };
                match (op, e.kind) {
                    (Some(op), ExprKind::Index(target, index)) => {
                        self.advance(); // = ou +=, -=...
                        let value = self.expr()?;
                        StmtKind::IndexAssign {
                            target: *target,
                            index: *index,
                            op,
                            value,
                        }
                    }
                    (Some(op), ExprKind::Field(target, field)) => {
                        self.advance();
                        let value = self.expr()?;
                        StmtKind::FieldAssign {
                            target: *target,
                            field,
                            op,
                            value,
                        }
                    }
                    (Some(_), _) => {
                        return Err(self.err_here(
                            "só dá para atribuir a uma variável (x = 1), a um item de lista (l[0] = 1) ou a um campo (p.x = 1)",
                        ));
                    }
                    (None, kind) => StmtKind::Expr(Expr { kind, ..e }),
                }
            }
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
            other => Err(self.err_here(format!(
                "esperava o fim da linha, encontrei {}",
                describe(other)
            ))),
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
        Ok(Stmt {
            kind: StmtKind::If {
                branches,
                else_body,
            },
            line,
            col,
        })
    }

    // ---------- expressões ----------

    fn expr(&mut self) -> PResult<Expr> {
        self.aninhado += 1;
        if self.aninhado > ANINHADO_MAX {
            return Err(self.err_here(&format!(
                "expressão aninhada demais (mais de {} níveis de parênteses, argumentos ou índices)",
                ANINHADO_MAX
            )));
        }
        let r = self.or_expr();
        self.aninhado -= 1;
        if let Some((line, col)) = self.funda.take() {
            return Err(CompileError::new(
                line,
                col,
                format!(
                    "expressão funda demais (mais de {} contas em cadeia); divida em partes",
                    ALTURA_MAX
                ),
            ));
        }
        r
    }

    fn alt(&self, e: &Expr) -> u32 {
        self.altura.get(e.id).copied().unwrap_or(1)
    }

    fn mk(&mut self, kind: ExprKind, line: usize, col: usize) -> Expr {
        let h = match &kind {
            ExprKind::Binary(_, l, r) => 1 + self.alt(l).max(self.alt(r)),
            ExprKind::Unary(_, x) => 1 + self.alt(x),
            _ => 1,
        };
        if h > ALTURA_MAX && self.funda.is_none() {
            self.funda = Some((line, col));
        }
        let id = self.new_id();
        if self.altura.len() <= id {
            self.altura.resize(id + 1, 1);
        }
        self.altura[id] = h;
        Expr {
            id,
            kind,
            line,
            col,
        }
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut left = self.and_expr()?;
        while self.check(&Tok::Or) {
            let t = self.advance();
            let right = self.and_expr()?;
            left = self.mk(
                ExprKind::Binary(BinOp::Or, Box::new(left), Box::new(right)),
                t.line,
                t.col,
            );
        }
        Ok(left)
    }

    fn and_expr(&mut self) -> PResult<Expr> {
        let mut left = self.not_expr()?;
        while self.check(&Tok::And) {
            let t = self.advance();
            let right = self.not_expr()?;
            left = self.mk(
                ExprKind::Binary(BinOp::And, Box::new(left), Box::new(right)),
                t.line,
                t.col,
            );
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

    /// Um nível de operadores que se agrupam da esquerda para a direita:
    /// a - b - c é (a - b) - c. `next` é o nível de baixo (mais forte), e
    /// `op_of` diz se o token atual é um operador deste nível.
    fn left_assoc(
        &mut self,
        next: fn(&mut Self) -> PResult<Expr>,
        op_of: fn(&Tok) -> Option<BinOp>,
    ) -> PResult<Expr> {
        let mut left = next(self)?;
        while let Some(op) = op_of(self.peek()) {
            let t = self.advance();
            let right = next(self)?;
            left = self.mk(
                ExprKind::Binary(op, Box::new(left), Box::new(right)),
                t.line,
                t.col,
            );
        }
        Ok(left)
    }

    fn bitor_expr(&mut self) -> PResult<Expr> {
        self.left_assoc(Self::bitxor_expr, |t| {
            (t == &Tok::Pipe).then_some(BinOp::BitOr)
        })
    }

    fn bitxor_expr(&mut self) -> PResult<Expr> {
        self.left_assoc(Self::bitand_expr, |t| {
            (t == &Tok::Caret).then_some(BinOp::BitXor)
        })
    }

    fn bitand_expr(&mut self) -> PResult<Expr> {
        self.left_assoc(Self::shift_expr, |t| {
            (t == &Tok::Amp).then_some(BinOp::BitAnd)
        })
    }

    fn shift_expr(&mut self) -> PResult<Expr> {
        self.left_assoc(Self::add_expr, |t| match t {
            Tok::Shl => Some(BinOp::Shl),
            Tok::Shr => Some(BinOp::Shr),
            _ => None,
        })
    }

    fn cmp_expr(&mut self) -> PResult<Expr> {
        let left = self.bitor_expr()?;
        let op = match self.peek() {
            Tok::EqEq => BinOp::Eq,
            Tok::NotEq => BinOp::Ne,
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            Tok::In => BinOp::In,
            Tok::Not if matches!(self.peek_at(1), Tok::In) => {
                self.advance(); // not; o `in` sai logo abaixo
                BinOp::NotIn
            }
            _ => return Ok(left),
        };
        let t = self.advance();
        let right = self.bitor_expr()?;
        if matches!(
            self.peek(),
            Tok::EqEq | Tok::NotEq | Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge | Tok::In
        ) {
            return Err(self.err_here("comparações encadeadas não são aceitas; use 'and'"));
        }
        Ok(self.mk(
            ExprKind::Binary(op, Box::new(left), Box::new(right)),
            t.line,
            t.col,
        ))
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
            left = self.mk(
                ExprKind::Binary(op, Box::new(left), Box::new(right)),
                t.line,
                t.col,
            );
        }
    }

    fn mul_expr(&mut self) -> PResult<Expr> {
        let mut left = self.unary_expr()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::SlashSlash => BinOp::FloorDiv,
                Tok::SlashSlashSlash => BinOp::FloatDiv,
                Tok::Percent => BinOp::Rem,
                _ => return Ok(left),
            };
            let t = self.advance();
            let right = self.unary_expr()?;
            left = self.mk(
                ExprKind::Binary(op, Box::new(left), Box::new(right)),
                t.line,
                t.col,
            );
        }
    }

    /// -x e ~x. Ficam abaixo do ** para que -2 ** 2 seja -(2 ** 2) = -4, como no Python.
    fn unary_expr(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            Tok::Minus => UnOp::Neg,
            Tok::Tilde => UnOp::BitNot,
            _ => return self.pow_expr(),
        };
        let t = self.advance();
        let e = self.unary_expr()?;
        Ok(self.mk(ExprKind::Unary(op, Box::new(e)), t.line, t.col))
    }

    /// a ** b. Agrupa da direita para a esquerda: 2 ** 3 ** 2 = 2 ** (3 ** 2).
    /// O lado direito pode ter sinal: 2 ** -1.
    fn pow_expr(&mut self) -> PResult<Expr> {
        let base = self.postfix_expr()?;
        if self.check(&Tok::StarStar) {
            let t = self.advance();
            let exp = self.unary_expr()?;
            return Ok(self.mk(
                ExprKind::Binary(BinOp::Pow, Box::new(base), Box::new(exp)),
                t.line,
                t.col,
            ));
        }
        Ok(base)
    }

    /// Depois de um valor: colchetes (texto[i], texto[a:b], texto[:b], texto[a:])
    /// campos (ponto.x) e métodos (lista.append(x)). Podem se repetir:
    /// m[0][1], texto[1:][0], linha.pontos[0].x.
    fn postfix_expr(&mut self) -> PResult<Expr> {
        let mut value = self.primary()?;
        loop {
            if self.check(&Tok::Dot) {
                let t = self.advance(); // .
                let member = self.ident("o nome de um campo ou método depois de '.'")?;
                if !self.eat(&Tok::LParen) {
                    value = self.mk(ExprKind::Field(Box::new(value), member), t.line, t.col);
                    continue;
                }
                let mut args = Vec::new();
                while !self.check(&Tok::RParen) {
                    args.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "')'")?;
                value = self.mk(
                    ExprKind::Method(Box::new(value), member, args),
                    t.line,
                    t.col,
                );
                continue;
            }
            if !self.check(&Tok::LBracket) {
                break;
            }
            let t = self.advance(); // [
            let start = if self.check(&Tok::Colon) {
                None
            } else {
                Some(Box::new(self.expr()?))
            };
            let kind = if self.eat(&Tok::Colon) {
                let end = if self.check(&Tok::RBracket) {
                    None
                } else {
                    Some(Box::new(self.expr()?))
                };
                ExprKind::Slice(Box::new(value), start, end)
            } else {
                // sem ':' é um índice, e o início é obrigatório
                match start {
                    Some(i) => ExprKind::Index(Box::new(value), i),
                    None => return Err(self.err_here("esperava um índice dentro de '[ ]'")),
                }
            };
            self.expect(&Tok::RBracket, "']'")?;
            value = self.mk(kind, t.line, t.col);
        }
        Ok(value)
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
            // [a, b, c]; aceita vírgula sobrando no fim: [a, b,]
            Tok::LBracket => {
                let mut items = Vec::new();
                while !self.check(&Tok::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RBracket, "']' para fechar a lista")?;
                ExprKind::List(items)
            }
            // {chave: valor, ...}; pode ocupar várias linhas
            Tok::LBrace => {
                let mut pairs = Vec::new();
                loop {
                    self.skip_newlines();
                    if self.check(&Tok::RBrace) {
                        break;
                    }
                    let k = self.expr()?;
                    self.expect(&Tok::Colon, "':' entre a chave e o valor")?;
                    let v = self.expr()?;
                    pairs.push((k, v));
                    self.skip_newlines();
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.skip_newlines();
                self.expect(&Tok::RBrace, "'}' para fechar o dicionário")?;
                ExprKind::Dict(pairs)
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
                return Err(CompileError::new(
                    line,
                    col,
                    format!("esperava uma expressão, encontrei {}", describe(&other)),
                ));
            }
        };
        Ok(self.mk(kind, line, col))
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(v) => format!("o número {}", v),
        Tok::Float(v) => format!("o número {}", crate::float_repr(*v)),
        Tok::Str(_) => "um texto".into(),
        Tok::Ident(s) => format!("'{}'", s),
        Tok::Newline => "o fim da linha".into(),
        Tok::Indent => "uma indentação".into(),
        Tok::Dedent => "o fim do bloco".into(),
        Tok::Eof => "o fim do arquivo".into(),
        other => format!("'{}'", symbol_text(other)),
    }
}

pub fn symbol_text(t: &Tok) -> &'static str {
    match t {
        Tok::Func => "func",
        Tok::Struct => "struct",
        Tok::Enum => "enum",
        Tok::Match => "match",
        Tok::Case => "case",
        Tok::In => "in",
        Tok::For => "for",
        Tok::Pass => "pass",
        Tok::Import => "import",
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
        Tok::LBracket => "[",
        Tok::Dot => ".",
        Tok::RBracket => "]",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        Tok::StarStar => "**",
        Tok::SlashSlash => "//",
        Tok::SlashSlashSlash => "///",
        Tok::Amp => "&",
        Tok::Pipe => "|",
        Tok::Caret => "^",
        Tok::Tilde => "~",
        Tok::Shl => "<<",
        Tok::Shr => ">>",
        Tok::PlusEq => "+=",
        Tok::MinusEq => "-=",
        Tok::StarEq => "*=",
        Tok::SlashEq => "/=",
        Tok::PercentEq => "%=",
        Tok::StarStarEq => "**=",
        Tok::SlashSlashEq => "//=",
        Tok::SlashSlashSlashEq => "///=",
        Tok::AmpEq => "&=",
        Tok::PipeEq => "|=",
        Tok::CaretEq => "^=",
        Tok::ShlEq => "<<=",
        Tok::ShrEq => ">>=",
        _ => "?",
    }
}

/// Para cada atribuição composta, a conta que ela faz: `+=` faz `+`.
fn compound_op(t: &Tok) -> Option<BinOp> {
    Some(match t {
        Tok::PlusEq => BinOp::Add,
        Tok::MinusEq => BinOp::Sub,
        Tok::StarEq => BinOp::Mul,
        Tok::SlashEq => BinOp::Div,
        Tok::PercentEq => BinOp::Rem,
        Tok::StarStarEq => BinOp::Pow,
        Tok::SlashSlashEq => BinOp::FloorDiv,
        Tok::SlashSlashSlashEq => BinOp::FloatDiv,
        Tok::AmpEq => BinOp::BitAnd,
        Tok::PipeEq => BinOp::BitOr,
        Tok::CaretEq => BinOp::BitXor,
        Tok::ShlEq => BinOp::Shl,
        Tok::ShrEq => BinOp::Shr,
        _ => return None,
    })
}
