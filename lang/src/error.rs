//! Erros de compilação com posição (linha e coluna) no código-fonte.

#[derive(Debug, Clone)]
pub struct CompileError {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

impl CompileError {
    pub fn new(line: usize, col: usize, msg: impl Into<String>) -> Self {
        CompileError {
            line,
            col,
            msg: msg.into(),
        }
    }

    /// Formata o erro mostrando a linha do código e um ^ embaixo da posição.
    pub fn render(&self, file: &str, src: &str) -> String {
        let text = src.lines().nth(self.line.saturating_sub(1)).unwrap_or("");
        let caret = " ".repeat(self.col.saturating_sub(1)) + "^";
        format!(
            "{}:{}:{}: erro: {}\n  {} | {}\n  {} | {}\n",
            file,
            self.line,
            self.col,
            self.msg,
            self.line,
            text,
            " ".repeat(self.line.to_string().len()),
            caret
        )
    }
}
