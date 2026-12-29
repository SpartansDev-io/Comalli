#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexemeKind {
    Word,
    Number,
    Text,
    QuotedIdentifier,
    Comment,
    Symbol,
}

#[derive(Debug, Clone, Copy)]
pub struct Lexeme<'a> {
    pub kind: LexemeKind,
    pub text: &'a str,
    pub start: usize,
    /// Paréntesis abiertos alrededor.
    pub depth: usize,
}

impl Lexeme<'_> {
    pub fn end(&self) -> usize {
        self.start + self.text.len()
    }

    pub fn is_word(&self, word: &str) -> bool {
        self.kind == LexemeKind::Word && self.text.eq_ignore_ascii_case(word)
    }
}

pub fn lex(sql: &str) -> Vec<Lexeme<'_>> {
    let mut lexemes = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    while let Some(first) = sql[start..].chars().next() {
        if first.is_whitespace() {
            start += first.len_utf8();
            continue;
        }
        let (kind, length) = measure(&sql[start..], first);
        if first == ')' {
            depth = depth.saturating_sub(1);
        }
        lexemes.push(Lexeme {
            kind,
            text: &sql[start..start + length],
            start,
            depth,
        });
        if first == '(' {
            depth += 1;
        }
        start += length;
    }
    lexemes
}

/// Sin los comentarios, que no cambian lo que hace una sentencia.
pub fn lex_code(sql: &str) -> Vec<Lexeme<'_>> {
    let mut lexemes = lex(sql);
    lexemes.retain(|lexeme| lexeme.kind != LexemeKind::Comment);
    lexemes
}

fn measure(rest: &str, first: char) -> (LexemeKind, usize) {
    if let Some(length) = comment_length(rest) {
        return (LexemeKind::Comment, length);
    }
    match first {
        '\'' | '"' => (LexemeKind::Text, quoted_length(rest, first)),
        '`' => (LexemeKind::QuotedIdentifier, quoted_length(rest, first)),
        _ if is_word(first) => {
            let kind = if first.is_ascii_digit() {
                LexemeKind::Number
            } else {
                LexemeKind::Word
            };
            (kind, rest.find(|c| !is_word(c)).unwrap_or(rest.len()))
        }
        _ => (LexemeKind::Symbol, first.len_utf8()),
    }
}

/// Un comentario ejecutable (`/*!`) no cuenta como comentario: su contenido es
/// código.
fn comment_length(rest: &str) -> Option<usize> {
    let is_line_comment = rest.starts_with('#')
        || rest
            .strip_prefix("--")
            .is_some_and(|after| after.chars().next().is_none_or(char::is_whitespace));
    if is_line_comment {
        Some(rest.find('\n').unwrap_or(rest.len()))
    } else if rest.starts_with("/*") && !rest.starts_with("/*!") {
        Some(rest.find("*/").map_or(rest.len(), |index| index + 2))
    } else {
        None
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Una comilla duplicada produce dos lexemas seguidos, lo que no cambia el
/// resultado.
fn quoted_length(rest: &str, quote: char) -> usize {
    let mut escaped = false;
    for (index, c) in rest.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' && quote != '`' {
            escaped = true;
        } else if c == quote {
            return index + c.len_utf8();
        }
    }
    rest.len()
}
