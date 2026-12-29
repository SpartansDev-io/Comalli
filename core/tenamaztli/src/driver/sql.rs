use crate::error::{ConnectionError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    /// Admite `LIMIT`, así que el servidor pagina.
    Select,
    /// Lectura sin `LIMIT` posible, como `SHOW`; se pagina al recibirla.
    Listing,
    Write,
}

pub struct Statement<'a> {
    pub kind: StatementKind,
    text: &'a str,
}

impl<'a> Statement<'a> {
    pub fn parse(sql: &'a str) -> Result<Self> {
        let text = sql.trim().trim_end_matches(';').trim_end();
        let keyword = first_keyword(text);
        if text.is_empty() {
            return Err(ConnectionError::InvalidQuery {
                detail: "no hay nada que ejecutar".into(),
            });
        }
        let kind = match keyword.to_ascii_uppercase().as_str() {
            "SELECT" | "WITH" | "TABLE" | "VALUES" => StatementKind::Select,
            "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" => StatementKind::Listing,
            _ => StatementKind::Write,
        };
        Ok(Self { kind, text })
    }

    /// Los paréntesis respetan el `LIMIT` propio de la consulta, y los saltos de
    /// línea evitan que un comentario final se trague el cierre.
    pub fn page_sql(&self, offset: usize, limit: usize) -> String {
        if self.kind == StatementKind::Select {
            format!("(\n{}\n) LIMIT {limit} OFFSET {offset}", self.text)
        } else {
            self.text.to_owned()
        }
    }
}

/// Un comentario ejecutable (`/*!`) no se salta: su contenido es código, y sin
/// palabra reconocida la sentencia se trata como escritura.
fn first_keyword(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        let after_comment = if rest.starts_with("--") || rest.starts_with('#') {
            rest.split_once('\n')
        } else if rest.starts_with("/*") && !rest.starts_with("/*!") {
            rest.split_once("*/")
        } else {
            break;
        };
        let Some((_, remaining)) = after_comment else {
            return "";
        };
        rest = remaining;
    }
    let end = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    &rest[..end]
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
            "-- solo un comentario",
        ] {
            assert_eq!(kind(sql), StatementKind::Write, "{sql}");
        }
    }

    #[test]
    fn rejects_empty_text() {
        assert!(Statement::parse(" ;\n").is_err());
    }

    #[test]
    fn paginates_only_selects() {
        let select = Statement::parse("SELECT 1 -- fin").unwrap();
        assert_eq!(
            select.page_sql(200, 201),
            "(\nSELECT 1 -- fin\n) LIMIT 201 OFFSET 200"
        );
        assert_eq!(
            Statement::parse("SHOW TABLES;").unwrap().page_sql(0, 201),
            "SHOW TABLES"
        );
    }
}
