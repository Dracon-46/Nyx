//! Leitor (lexer): transforma o texto do programa em uma lista de tokens.
//!
//! Aceita os dois estilos de bloco:
//! - indentação (como Python): gera tokens `Indent`/`Dedent` quando o recuo muda;
//! - chaves: dentro de `{ }` a indentação é ignorada e as quebras de linha
//!   viram separadores de comandos.
//!
//! Dentro de `( )` as quebras de linha são ignoradas, então uma chamada pode
//! ocupar várias linhas.

use crate::error::CompileError;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),
    // palavras-chave
    Func,
    Struct,
    Enum,
    Match,
    Case,
    In,
    For,
    Pass,
    Import,
    Return,
    If,
    Elif,
    Else,
    While,
    Break,
    Continue,
    True,
    False,
    And,
    Or,
    Not,
    // símbolos
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,        // **   potência
    SlashSlash,      // //   divisão arredondada para baixo
    SlashSlashSlash, // ///  divisão que sempre dá float
    Amp,             // &    e bit a bit
    Pipe,            // |    ou bit a bit
    Caret,           // ^    ou exclusivo bit a bit
    Tilde,           // ~    inverte os bits
    Shl,             // <<   desloca bits para a esquerda
    Shr,             // >>   desloca bits para a direita
    // atribuição composta: x += 1 é o mesmo que x = x + 1
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    StarStarEq,
    SlashSlashEq,
    SlashSlashSlashEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Assign,
    Colon,
    Comma,
    Semi,
    Arrow,
    LParen,
    RParen,
    LBracket, // [
    Dot,      // .  (lista.append)
    RBracket, // ]
    LBrace,
    RBrace,
    // estrutura
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub line: usize,
    pub col: usize,
}

pub fn lex(src: &str) -> Result<Vec<Token>, CompileError> {
    Lexer::new(src).run()
}

struct Lexer<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
    out: Vec<Token>,
    indents: Vec<usize>,
    brackets: Vec<char>,
    at_line_start: bool,
    _src: &'a str,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Lexer {
            chars: src.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            out: Vec::new(),
            indents: vec![0],
            brackets: Vec::new(),
            at_line_start: true,
            _src: src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn push(&mut self, tok: Tok, line: usize, col: usize) {
        self.out.push(Token { tok, line, col });
    }

    fn err(&self, line: usize, col: usize, msg: impl Into<String>) -> CompileError {
        CompileError::new(line, col, msg)
    }

    /// Indentação só conta fora de qualquer par de ( ), [ ] ou { }.
    fn indentation_active(&self) -> bool {
        self.brackets.is_empty()
    }

    /// Quebra de linha é separador fora de ( ) e [ ]: no topo ou dentro de { }.
    fn newline_significant(&self) -> bool {
        matches!(self.brackets.last(), None | Some('{'))
    }

    fn push_newline(&mut self, line: usize, col: usize) {
        if !self.newline_significant() {
            return;
        }
        match self.out.last().map(|t| &t.tok) {
            None | Some(Tok::Newline) | Some(Tok::Indent) | Some(Tok::LBrace) | Some(Tok::Semi) => {
            }
            _ => self.push(Tok::Newline, line, col),
        }
    }

    fn run(mut self) -> Result<Vec<Token>, CompileError> {
        loop {
            if self.at_line_start && self.indentation_active() {
                self.handle_indentation()?;
            }
            self.at_line_start = false;
            let (line, col) = (self.line, self.col);
            let c = match self.peek() {
                None => break,
                Some(c) => c,
            };
            match c {
                ' ' | '\r' => {
                    self.bump();
                }
                '\t' => return Err(self.err(line, col, "tab não é permitido; use espaços")),
                '#' => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                '\n' => {
                    self.bump();
                    self.push_newline(line, col);
                    self.at_line_start = true;
                }
                '0'..='9' => self.number()?,
                '"' => self.string()?,
                c if starts_name(c) => self.ident(),
                _ => self.symbol()?,
            }
        }
        let (line, col) = (self.line, self.col);
        if let Some(b) = self.brackets.last() {
            return Err(self.err(line, col, format!("'{}' aberto e nunca fechado", b)));
        }
        self.push_newline(line, col);
        while self.indents.len() > 1 {
            self.indents.pop();
            self.push(Tok::Dedent, line, col);
        }
        self.push(Tok::Eof, line, col);
        Ok(self.out)
    }

    /// No começo de cada linha (fora de chaves/parênteses) mede o recuo e
    /// gera Indent/Dedent. Linhas vazias ou só com comentário não contam.
    fn handle_indentation(&mut self) -> Result<(), CompileError> {
        loop {
            let mut width = 0;
            let mut p = self.pos;
            while let Some(&c) = self.chars.get(p) {
                match c {
                    ' ' => width += 1,
                    '\t' => {
                        return Err(self.err(
                            self.line,
                            width + 1,
                            "tab não é permitido; use espaços",
                        ));
                    }
                    _ => break,
                }
                p += 1;
            }
            match self.chars.get(p) {
                // linha vazia ou só comentário: pula inteira
                Some('\n') | Some('\r') | Some('#') => {
                    while let Some(c) = self.peek() {
                        self.bump();
                        if c == '\n' {
                            break;
                        }
                    }
                    continue;
                }
                None => return Ok(()),
                _ => {}
            }
            for _ in self.pos..p {
                self.bump();
            }
            let line = self.line;
            let current = *self.indents.last().unwrap();
            if width > current {
                self.indents.push(width);
                self.push(Tok::Indent, line, 1);
            } else if width < current {
                while width < *self.indents.last().unwrap() {
                    self.indents.pop();
                    self.push(Tok::Dedent, line, 1);
                }
                if width != *self.indents.last().unwrap() {
                    return Err(self.err(
                        line,
                        width + 1,
                        "a indentação não bate com nenhum bloco de fora",
                    ));
                }
            }
            return Ok(());
        }
    }

    fn number(&mut self) -> Result<(), CompileError> {
        let (line, col) = (self.line, self.col);
        let mut s = String::new();
        let mut is_float = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '_' {
                if c != '_' {
                    s.push(c);
                }
                self.bump();
            } else if c == '.' && !is_float && self.peek2().is_some_and(|d| d.is_ascii_digit()) {
                is_float = true;
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        // expoente: 1e9, 2.5e-3, 6.02E+23 (sempre float, como no Python).
        // Só vira expoente se vier um dígito depois do e (e do sinal): em
        // `2e` ou `3else` o e começa outra palavra.
        if matches!(self.peek(), Some('e' | 'E')) {
            let sinal = matches!(self.chars.get(self.pos + 1), Some('+' | '-'));
            let dig = self.pos + if sinal { 2 } else { 1 };
            if self.chars.get(dig).is_some_and(|d| d.is_ascii_digit()) {
                is_float = true;
                s.push('e');
                self.bump();
                if sinal {
                    s.push(self.bump().unwrap_or('+'));
                }
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() || c == '_' {
                        if c != '_' {
                            s.push(c);
                        }
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }
        if is_float {
            let v: f64 = s
                .parse()
                .map_err(|_| self.err(line, col, "número com ponto inválido"))?;
            if !v.is_finite() {
                return Err(self.err(line, col, "número float grande demais (passa de 1.8e308)"));
            }
            self.push(Tok::Float(v), line, col);
        } else {
            let v: i64 = s
                .parse()
                .map_err(|_| self.err(line, col, "número inteiro grande demais para int"))?;
            self.push(Tok::Int(v), line, col);
        }
        Ok(())
    }

    fn string(&mut self) -> Result<(), CompileError> {
        let (line, col) = (self.line, self.col);
        self.bump(); // abre aspas
        let mut s = String::new();
        loop {
            match self.bump() {
                None | Some('\n') => {
                    return Err(self.err(line, col, "texto sem aspas de fechamento"));
                }
                Some('"') => break,
                Some('\\') => match self.bump() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some('\\') => s.push('\\'),
                    Some('"') => s.push('"'),
                    Some('0') => s.push('\0'),
                    _ => {
                        return Err(self.err(
                            self.line,
                            self.col,
                            "barra invertida desconhecida dentro do texto",
                        ));
                    }
                },
                Some(c) => s.push(c),
            }
        }
        self.push(Tok::Str(s), line, col);
        Ok(())
    }

    fn ident(&mut self) {
        let (line, col) = (self.line, self.col);
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if starts_name(c) || c.is_ascii_digit() {
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        let tok = match s.as_str() {
            "func" => Tok::Func,
            "struct" => Tok::Struct,
            "enum" => Tok::Enum,
            "match" => Tok::Match,
            "case" => Tok::Case,
            "in" => Tok::In,
            "for" => Tok::For,
            "pass" => Tok::Pass,
            "import" => Tok::Import,
            "return" => Tok::Return,
            "if" => Tok::If,
            "elif" => Tok::Elif,
            "else" => Tok::Else,
            "while" => Tok::While,
            "break" => Tok::Break,
            "continue" => Tok::Continue,
            "true" => Tok::True,
            "false" => Tok::False,
            "and" => Tok::And,
            "or" => Tok::Or,
            "not" => Tok::Not,
            _ => Tok::Ident(s),
        };
        self.push(tok, line, col);
    }

    /// Maximal munch: tenta o sinal mais comprido primeiro (4, 3, 2 e 1
    /// caracteres). Assim `**=` vira um token só, e não `**` seguido de `=`.
    fn symbol(&mut self) -> Result<(), CompileError> {
        let (line, col) = (self.line, self.col);
        for len in (1..=4).rev() {
            if self.pos + len > self.chars.len() {
                continue;
            }
            let text: String = self.chars[self.pos..self.pos + len].iter().collect();
            if let Some(tok) = symbol_tok(&text) {
                for _ in 0..len {
                    self.bump();
                }
                return self.push_symbol(tok, line, col);
            }
        }
        let c = self.peek().unwrap();
        Err(self.err(line, col, format!("caractere inesperado '{}'", c)))
    }

    /// Guarda o sinal. Parênteses, colchetes e chaves também atualizam a pilha `brackets`.
    fn push_symbol(&mut self, tok: Tok, line: usize, col: usize) -> Result<(), CompileError> {
        match tok {
            Tok::LParen => self.brackets.push('('),
            Tok::LBracket => self.brackets.push('['),
            Tok::LBrace => self.brackets.push('{'),
            Tok::RParen | Tok::RBracket | Tok::RBrace => {
                let (open, close) = match tok {
                    Tok::RParen => ('(', ')'),
                    Tok::RBracket => ('[', ']'),
                    _ => ('{', '}'),
                };
                match self.brackets.pop() {
                    Some(b) if b == open => {}
                    _ => return Err(self.err(line, col, format!("'{}' inesperado", close))),
                }
                if tok == Tok::RBrace {
                    // fecha o último comando do bloco antes do '}'
                    if !matches!(
                        self.out.last().map(|t| &t.tok),
                        Some(Tok::Newline) | Some(Tok::LBrace) | Some(Tok::Semi)
                    ) {
                        self.push(Tok::Newline, line, col);
                    }
                }
            }
            _ => {}
        }
        self.push(tok, line, col);
        Ok(())
    }
}

/// Nomes começam com letra ASCII, `_` ou qualquer caractere fora do ASCII
/// (letras acentuadas: `ação`). Depois, também dígitos. A regra é a mesma do
/// lexer escrito em Nyx, que olha bytes e não tem tabela de letras Unicode.
fn starts_name(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

/// Todos os sinais da linguagem. É o mesmo papel do dicionário SINAIS do leitor em Python.
fn symbol_tok(text: &str) -> Option<Tok> {
    Some(match text {
        // contas
        "+" => Tok::Plus,
        "-" => Tok::Minus,
        "*" => Tok::Star,
        "/" => Tok::Slash,
        "%" => Tok::Percent,
        "**" => Tok::StarStar,
        "//" => Tok::SlashSlash,
        "///" => Tok::SlashSlashSlash,
        // comparação
        "==" => Tok::EqEq,
        "!=" => Tok::NotEq,
        "<" => Tok::Lt,
        "<=" => Tok::Le,
        ">" => Tok::Gt,
        ">=" => Tok::Ge,
        // bit a bit
        "&" => Tok::Amp,
        "|" => Tok::Pipe,
        "^" => Tok::Caret,
        "~" => Tok::Tilde,
        "<<" => Tok::Shl,
        ">>" => Tok::Shr,
        // atribuição
        "=" => Tok::Assign,
        "+=" => Tok::PlusEq,
        "-=" => Tok::MinusEq,
        "*=" => Tok::StarEq,
        "/=" => Tok::SlashEq,
        "%=" => Tok::PercentEq,
        "**=" => Tok::StarStarEq,
        "//=" => Tok::SlashSlashEq,
        "///=" => Tok::SlashSlashSlashEq,
        "&=" => Tok::AmpEq,
        "|=" => Tok::PipeEq,
        "^=" => Tok::CaretEq,
        "<<=" => Tok::ShlEq,
        ">>=" => Tok::ShrEq,
        // pontuação
        "->" => Tok::Arrow,
        ":" => Tok::Colon,
        "," => Tok::Comma,
        "." => Tok::Dot,
        ";" => Tok::Semi,
        "(" => Tok::LParen,
        ")" => Tok::RParen,
        "[" => Tok::LBracket,
        "]" => Tok::RBracket,
        "{" => Tok::LBrace,
        "}" => Tok::RBrace,
        _ => return None,
    })
}
