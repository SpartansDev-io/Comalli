use crate::error::{ConnectionError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    /// Admite `LIMIT`, así que el servidor pagina.
    Select,
    /// Lectura sin `LIMIT` posible, como `SHOW`; se pagina al recibirla.
    Listing,
    Write,
}

const WITH_VERBS: [&str; 7] = [
    "SELECT", "TABLE", "VALUES", "UPDATE", "DELETE", "INSERT", "REPLACE",
];

pub struct Statement<'a> {
    pub kind: StatementKind,
    text: &'a str,
}

impl<'a> Statement<'a> {
    pub fn parse(sql: &'a str) -> Result<Self> {
        let tokens = tokenize(sql);
        let last = tokens.iter().rfind(|token| token.text != ";");
        let end = last.map_or(0, |token| token.end);
        if end == 0 {
            return Err(ConnectionError::InvalidQuery {
                detail: "no hay nada que ejecutar".into(),
            });
        }
        Ok(Self {
            kind: classify(&tokens),
            text: &sql[..end],
        })
    }

    /// Los paréntesis respetan el `LIMIT` propio de la consulta.
    pub fn page_sql(&self, offset: usize, limit: usize) -> String {
        if self.kind == StatementKind::Select {
            format!("(\n{}\n) LIMIT {limit} OFFSET {offset}", self.text)
        } else {
            self.text.to_owned()
        }
    }
}

struct Token<'a> {
    text: &'a str,
    end: usize,
    depth: usize,
}

fn classify(tokens: &[Token]) -> StatementKind {
    let first = tokens.iter().position(|token| token.text != "(");
    let Some(first) = first.map(|index| &tokens[index]) else {
        return StatementKind::Write;
    };
    match first.text.to_ascii_uppercase().as_str() {
        "SELECT" | "TABLE" | "VALUES" => StatementKind::Select,
        "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" => StatementKind::Listing,
        "WITH" => classify_with(tokens, first.depth),
        _ => StatementKind::Write,
    }
}

/// Un `WITH` puede preceder a un `UPDATE` o `DELETE`: decide el primer verbo que
/// quede fuera de los paréntesis de las tablas temporales.
fn classify_with(tokens: &[Token], depth: usize) -> StatementKind {
    let verb = tokens
        .iter()
        .filter(|token| token.depth == depth)
        .map(|token| token.text.to_ascii_uppercase())
        .find(|word| WITH_VERBS.contains(&word.as_str()));
    match verb.as_deref() {
        Some("SELECT" | "TABLE" | "VALUES") => StatementKind::Select,
        _ => StatementKind::Write,
    }
}

/// Separa el código de los espacios y comentarios.
fn tokenize(sql: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    while let Some(first) = sql[start..].chars().next() {
        let rest = &sql[start..];
        if let Some(length) = ignorable_length(rest, first) {
            start += length;
            continue;
        }
        let end = start + token_length(rest, first);
        if first == ')' {
            depth = depth.saturating_sub(1);
        }
        tokens.push(Token {
            text: &sql[start..end],
            end,
            depth,
        });
        if first == '(' {
            depth += 1;
        }
        start = end;
    }
    tokens
}

/// Un comentario ejecutable (`/*!`) no se ignora: su contenido es código, y como
/// no empieza con un verbo la sentencia se trata como escritura.
fn ignorable_length(rest: &str, first: char) -> Option<usize> {
    let line_comment = rest.starts_with('#')
        || rest
            .strip_prefix("--")
            .is_some_and(|after| after.chars().next().is_none_or(char::is_whitespace));
    if first.is_whitespace() {
        Some(first.len_utf8())
    } else if line_comment {
        Some(length_through(rest, "\n"))
    } else if rest.starts_with("/*") && !rest.starts_with("/*!") {
        Some(length_through(rest, "*/"))
    } else {
        None
    }
}

fn length_through(rest: &str, terminator: &str) -> usize {
    rest.find(terminator)
        .map_or(rest.len(), |index| index + terminator.len())
}

fn token_length(rest: &str, first: char) -> usize {
    match first {
        '\'' | '"' | '`' => quoted_length(rest, first),
        _ if is_word(first) => rest.find(|c| !is_word(c)).unwrap_or(rest.len()),
        _ => first.len_utf8(),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Una comilla duplicada produce dos tokens seguidos, lo que no cambia el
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

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(sql: &str) -> StatementKind {
        Statement::parse(sql).unwrap().kind
    }

    #[test]
    fn recognizes_reads_behind_comments_and_parentheses() {
        assert_eq!(kind("select 1"), StatementKind::Select);
        assert_eq!(
            kind("-- nota\n/* otra */ (SELECT 1)"),
            StatementKind::Select
        );
        assert_eq!(kind("# nota\nshow tables;"), StatementKind::Listing);
    }

    #[test]
    fn treats_everything_else_as_a_write() {
        for sql in [
            "DELETE FROM t",
            "SET SESSION TRANSACTION READ WRITE",
            "/*! DELETE FROM t */",
            "/*!50000 SELECT */ 1",
            "CALL p()",
            "WITH x AS (SELECT 1) DELETE FROM t",
            "WITH x AS (SELECT ')') UPDATE t SET a = 1",
        ] {
            assert_eq!(kind(sql), StatementKind::Write, "{sql}");
        }
    }

    #[test]
    fn with_followed_by_select_is_a_read() {
        let sql = "WITH a AS (DELETE), b AS (SELECT 1) SELECT * FROM a";
        assert_eq!(kind(sql), StatementKind::Select);
        assert_eq!(
            kind("(WITH a AS (SELECT 1) TABLE a)"),
            StatementKind::Select
        );
    }

    #[test]
    fn rejects_text_without_code() {
        assert!(Statement::parse(" ;\n").is_err());
        assert!(Statement::parse("-- solo un comentario").is_err());
    }

    #[test]
    fn paginates_only_selects_and_drops_what_follows_them() {
        for sql in ["SELECT ';'", "SELECT ';' -- fin", "SELECT ';'; /* fin */ ;"] {
            assert_eq!(
                Statement::parse(sql).unwrap().page_sql(200, 201),
                "(\nSELECT ';'\n) LIMIT 201 OFFSET 200"
            );
        }
        assert_eq!(
            Statement::parse("SHOW TABLES;").unwrap().page_sql(0, 201),
            "SHOW TABLES"
        );
    }
}
