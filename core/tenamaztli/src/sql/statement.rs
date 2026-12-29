use super::lexer::{Lexeme, lex_code};
use crate::error::{ConnectionError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    /// Admite `LIMIT`, así que el servidor pagina.
    Select,
    /// Lectura sin `LIMIT` posible, como `SHOW`; se pagina al recibirla.
    Listing,
    Write,
}

const VERBS_AFTER_WITH: [&str; 7] = [
    "SELECT", "TABLE", "VALUES", "UPDATE", "DELETE", "INSERT", "REPLACE",
];

pub struct Statement<'a> {
    pub kind: StatementKind,
    text: &'a str,
}

impl<'a> Statement<'a> {
    pub fn parse(sql: &'a str) -> Result<Self> {
        let lexemes = lex_code(sql);
        let last = lexemes.iter().rfind(|lexeme| lexeme.text != ";");
        let end = last.map_or(0, Lexeme::end);
        if end == 0 {
            return Err(ConnectionError::InvalidQuery {
                detail: "no hay nada que ejecutar".into(),
            });
        }
        Ok(Self {
            kind: classify(&lexemes),
            text: &sql[..end],
        })
    }

    /// Para volver a ejecutar un resultado, algo que nunca debe repetir una
    /// escritura.
    pub fn parse_read(sql: &'a str) -> Result<Self> {
        let statement = Self::parse(sql)?;
        if statement.kind == StatementKind::Write {
            return Err(ConnectionError::InvalidQuery {
                detail: "solo se puede volver a leer una consulta".into(),
            });
        }
        Ok(statement)
    }

    /// Filas que hay que descartar al recibirlas porque el servidor no las saltó.
    pub fn rows_to_skip(&self, offset: usize) -> usize {
        match self.kind {
            StatementKind::Listing => offset,
            StatementKind::Select | StatementKind::Write => 0,
        }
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

/// Un comentario ejecutable no empieza con un verbo, así que cae en escritura.
fn classify(lexemes: &[Lexeme]) -> StatementKind {
    let verb = main_verb(lexemes).map(|verb| verb.text.to_ascii_uppercase());
    match verb.as_deref() {
        Some("SELECT" | "TABLE" | "VALUES") => StatementKind::Select,
        Some("SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN") => StatementKind::Listing,
        _ => StatementKind::Write,
    }
}

/// Un `WITH` puede preceder a un `UPDATE` o `DELETE`: decide el primer verbo que
/// quede fuera de los paréntesis de las tablas temporales.
fn verb_after_with<'a>(lexemes: &[Lexeme<'a>], depth: usize) -> Option<Lexeme<'a>> {
    lexemes
        .iter()
        .filter(|lexeme| lexeme.depth == depth)
        .find(|lexeme| VERBS_AFTER_WITH.iter().any(|verb| lexeme.is_word(verb)))
        .copied()
}

/// La palabra que dice qué hace la sentencia.
pub fn main_verb<'a>(lexemes: &[Lexeme<'a>]) -> Option<Lexeme<'a>> {
    let first = lexemes.iter().find(|lexeme| lexeme.text != "(")?;
    if first.is_word("WITH") {
        verb_after_with(lexemes, first.depth)
    } else {
        Some(*first)
    }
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
