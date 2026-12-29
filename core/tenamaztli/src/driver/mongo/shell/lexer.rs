#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Word,
    Number,
    Text,
    Regex,
    /// Texto o expresión regular sin cerrar.
    Unfinished,
    Comment,
    Symbol,
}

#[derive(Debug, Clone, Copy)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
    pub start: usize,
}

impl Token<'_> {
    pub fn end(&self) -> usize {
        self.start + self.text.len()
    }

    pub fn opens(&self) -> bool {
        self.kind == TokenKind::Symbol && matches!(self.text, "{" | "[" | "(")
    }

    pub fn closes(&self) -> bool {
        self.kind == TokenKind::Symbol && matches!(self.text, "}" | "]" | ")")
    }
}

pub fn lex(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut start = 0;
    while let Some(first) = text[start..].chars().next() {
        if first.is_whitespace() {
            start += first.len_utf8();
            continue;
        }
        let (kind, length) = measure(&text[start..], first);
        tokens.push(Token {
            kind,
            text: &text[start..start + length],
            start,
        });
        start += length;
    }
    tokens
}

pub fn lex_code(text: &str) -> Vec<Token<'_>> {
    let mut tokens = lex(text);
    tokens.retain(|token| token.kind != TokenKind::Comment);
    tokens
}

fn measure(rest: &str, first: char) -> (TokenKind, usize) {
    if rest.starts_with("//") {
        return (TokenKind::Comment, rest.find('\n').unwrap_or(rest.len()));
    }
    if let Some(comment) = rest.strip_prefix("/*") {
        let end = comment.find("*/").map_or(rest.len(), |index| index + 4);
        return (TokenKind::Comment, end);
    }
    match first {
        '"' | '\'' | '`' => quoted(rest, first),
        '/' => regex(rest),
        _ if starts_number(rest) => (TokenKind::Number, number_length(rest)),
        _ if is_word(first) => {
            let length = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            (TokenKind::Word, length)
        }
        _ => (TokenKind::Symbol, first.len_utf8()),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Con signo incluido: no hay restas que confundir.
fn starts_number(rest: &str) -> bool {
    let digits = rest.strip_prefix('-').unwrap_or(rest);
    let digits = digits.strip_prefix('.').unwrap_or(digits);
    digits.starts_with(|c: char| c.is_ascii_digit())
}

fn number_length(rest: &str) -> usize {
    let mut previous = ' ';
    for (index, c) in rest.char_indices() {
        let is_sign = matches!(c, '-' | '+') && (index == 0 || matches!(previous, 'e' | 'E'));
        if !is_sign && c != '.' && !is_word(c) {
            return index;
        }
        previous = c;
    }
    rest.len()
}

/// Sin cerrar llega hasta el final de su línea, para no teñir el resto. Solo entre
/// acentos graves puede ocupar varias.
fn quoted(rest: &str, quote: char) -> (TokenKind, usize) {
    let mut is_escaped = false;
    for (index, c) in rest.char_indices().skip(1) {
        if is_escaped {
            is_escaped = false;
        } else if c == '\\' {
            is_escaped = true;
        } else if c == quote {
            return (TokenKind::Text, index + 1);
        } else if c == '\n' && quote != '`' {
            return (TokenKind::Unfinished, index);
        }
    }
    (TokenKind::Unfinished, rest.len())
}

/// Entre corchetes, una `/` es parte de la expresión.
fn regex(rest: &str) -> (TokenKind, usize) {
    let mut is_escaped = false;
    let mut is_in_class = false;
    for (index, c) in rest.char_indices().skip(1) {
        match c {
            '\n' => return (TokenKind::Unfinished, index),
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '[' => is_in_class = true,
            ']' => is_in_class = false,
            '/' if !is_in_class => {
                let flags = &rest[index + 1..];
                let length = flags.find(|c| !is_word(c)).unwrap_or(flags.len());
                return (TokenKind::Regex, index + 1 + length);
            }
            _ => {}
        }
    }
    (TokenKind::Unfinished, rest.len())
}
