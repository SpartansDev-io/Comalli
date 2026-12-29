/// Variante de SQL: cambia cómo se escriben nombres, textos y comentarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SqlDialect {
    MySql,
    Postgres,
}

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

pub fn lex(sql: &str, dialect: SqlDialect) -> Vec<Lexeme<'_>> {
    let mut lexemes = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    while let Some(first) = sql[start..].chars().next() {
        if first.is_whitespace() {
            start += first.len_utf8();
            continue;
        }
        let (kind, length) = measure(&sql[start..], first, dialect);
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
pub fn lex_code(sql: &str, dialect: SqlDialect) -> Vec<Lexeme<'_>> {
    let mut lexemes = lex(sql, dialect);
    lexemes.retain(|lexeme| lexeme.kind != LexemeKind::Comment);
    lexemes
}

fn measure(rest: &str, first: char, dialect: SqlDialect) -> (LexemeKind, usize) {
    if let Some(length) = comment_length(rest, dialect) {
        return (LexemeKind::Comment, length);
    }
    let special = match dialect {
        SqlDialect::MySql => measure_mysql_quotes(rest, first),
        SqlDialect::Postgres => measure_postgres_quotes(rest, first),
    };
    if let Some(quoted) = special {
        return quoted;
    }
    if is_word(first) {
        let kind = if first.is_ascii_digit() {
            LexemeKind::Number
        } else {
            LexemeKind::Word
        };
        return (kind, rest.find(|c| !is_word(c)).unwrap_or(rest.len()));
    }
    (LexemeKind::Symbol, first.len_utf8())
}

fn measure_mysql_quotes(rest: &str, first: char) -> Option<(LexemeKind, usize)> {
    match first {
        '\'' | '"' => Some((LexemeKind::Text, quoted_length(rest, first, true))),
        '`' => Some((
            LexemeKind::QuotedIdentifier,
            quoted_length(rest, first, false),
        )),
        _ => None,
    }
}

/// `\` solo escapa en los textos con prefijo, como `E'it\'s'`.
fn measure_postgres_quotes(rest: &str, first: char) -> Option<(LexemeKind, usize)> {
    match first {
        '\'' => Some((LexemeKind::Text, quoted_length(rest, first, false))),
        '"' => Some((
            LexemeKind::QuotedIdentifier,
            quoted_length(rest, first, false),
        )),
        'E' | 'e' if rest[1..].starts_with('\'') => {
            Some((LexemeKind::Text, 1 + quoted_length(&rest[1..], '\'', true)))
        }
        '$' => Some((LexemeKind::Text, dollar_quoted_length(rest)?)),
        _ => None,
    }
}

/// Texto entre dos marcas iguales, como `$$…$$` o `$cuerpo$…$cuerpo$`.
fn dollar_quoted_length(rest: &str) -> Option<usize> {
    let name = rest[1..].find('$').map(|end| &rest[1..=end])?;
    if name.starts_with(|c: char| c.is_ascii_digit()) || !name.chars().all(is_word) {
        return None;
    }
    let mark = name.len() + 2;
    let end = rest[mark..].find(&rest[..mark]);
    Some(end.map_or(rest.len(), |end| mark + end + mark))
}

/// En `MySQL` un comentario ejecutable (`/*!`) no cuenta como comentario: su
/// contenido es código.
fn comment_length(rest: &str, dialect: SqlDialect) -> Option<usize> {
    let is_mysql = dialect == SqlDialect::MySql;
    let is_line_comment = (is_mysql && rest.starts_with('#'))
        || rest
            .strip_prefix("--")
            .is_some_and(|after| !is_mysql || after.chars().next().is_none_or(char::is_whitespace));
    if is_line_comment {
        Some(rest.find('\n').unwrap_or(rest.len()))
    } else if !rest.starts_with("/*") || (is_mysql && rest.starts_with("/*!")) {
        None
    } else if is_mysql {
        Some(rest.find("*/").map_or(rest.len(), |index| index + 2))
    } else {
        Some(nested_comment_length(rest))
    }
}

fn nested_comment_length(rest: &str) -> usize {
    let mut depth = 0;
    let mut position = 0;
    while let Some(found) = rest[position..].find(['/', '*']) {
        position += found;
        if rest[position..].starts_with("/*") {
            depth += 1;
            position += 2;
        } else if rest[position..].starts_with("*/") {
            depth -= 1;
            position += 2;
        } else {
            position += 1;
        }
        if depth == 0 {
            return position;
        }
    }
    rest.len()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Una comilla duplicada produce dos lexemas seguidos, lo que no cambia el
/// resultado.
fn quoted_length(rest: &str, quote: char, has_escapes: bool) -> usize {
    let mut escaped = false;
    for (index, c) in rest.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' && has_escapes {
            escaped = true;
        } else if c == quote {
            return index + c.len_utf8();
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sql: &str) -> Vec<&str> {
        lex_code(sql, SqlDialect::Postgres)
            .iter()
            .map(|lexeme| lexeme.text)
            .collect()
    }

    #[test]
    fn reads_postgres_quotes() {
        assert_eq!(texts(r"'a\' ;"), [r"'a\'", ";"]);
        assert_eq!(texts(r"E'a\';' ;"), [r"E'a\';'", ";"]);
        assert_eq!(texts("$$a;b$$ ;"), ["$$a;b$$", ";"]);
        assert_eq!(texts("$ñ$a;$$;b$ñ$ ;"), ["$ñ$a;$$;b$ñ$", ";"]);
        assert_eq!(texts("$1 + $2"), ["$1", "+", "$2"]);
        assert_eq!(texts("\"a;b\" é"), ["\"a;b\"", "é"]);
    }

    #[test]
    fn skips_postgres_comments() {
        assert_eq!(texts("/* a /* b */ ; */ 1 --x;\n# 2"), ["1", "#", "2"]);
        assert_eq!(texts("/*! ; */ 1 /* sin fin"), ["1"]);
    }
}
