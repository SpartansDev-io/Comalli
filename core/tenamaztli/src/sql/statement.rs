use super::lexer::{Lexeme, SqlDialect, lex_code};
use crate::error::{ConnectionError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    /// Admite `LIMIT`, así que el servidor pagina.
    Select,
    /// Lectura sin `LIMIT` posible, como `SHOW`; se pagina al recibirla.
    Listing,
    Write,
}

const VERBS_AFTER_WITH: [&str; 8] = [
    "SELECT", "TABLE", "VALUES", "UPDATE", "DELETE", "INSERT", "REPLACE", "MERGE",
];
const CLAUSES_AFTER_FROM: [&str; 6] = ["WHERE", "GROUP", "HAVING", "ORDER", "LIMIT", "OFFSET"];
const ROW_CHANGING_VERBS: [&str; 4] = ["INSERT", "UPDATE", "DELETE", "MERGE"];

pub struct Statement<'a> {
    pub kind: StatementKind,
    /// Sin combinaciones: cada fila del resultado es una fila de esa tabla.
    pub reads_one_table: bool,
    dialect: SqlDialect,
    text: &'a str,
}

impl<'a> Statement<'a> {
    pub fn parse(sql: &'a str, dialect: SqlDialect) -> Result<Self> {
        let lexemes = lex_code(sql, dialect);
        let last = lexemes.iter().rfind(|lexeme| lexeme.text != ";");
        let end = last.map_or(0, Lexeme::end);
        if end == 0 {
            return Err(ConnectionError::InvalidQuery {
                detail: "no hay nada que ejecutar".into(),
            });
        }
        Ok(Self {
            kind: classify(&lexemes, dialect),
            reads_one_table: reads_one_table(&lexemes),
            dialect,
            text: &sql[..end],
        })
    }

    /// Para volver a ejecutar un resultado, algo que nunca debe repetir una
    /// escritura.
    pub fn parse_read(sql: &'a str, dialect: SqlDialect) -> Result<Self> {
        let statement = Self::parse(sql, dialect)?;
        if statement.kind == StatementKind::Write {
            return Err(ConnectionError::InvalidQuery {
                detail: "solo se puede volver a leer una consulta".into(),
            });
        }
        Ok(statement)
    }

    pub fn text(&self) -> &'a str {
        self.text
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
        if self.kind != StatementKind::Select {
            return self.text.to_owned();
        }
        let query = match self.dialect {
            SqlDialect::MySql => format!("(\n{}\n)", self.text),
            // PostgreSQL rechaza un segundo `LIMIT` sobre los mismos paréntesis.
            SqlDialect::Postgres => format!("SELECT * FROM (\n{}\n) AS comalli", self.text),
        };
        format!("{query} LIMIT {limit} OFFSET {offset}")
    }
}

fn reads_one_table(lexemes: &[Lexeme]) -> bool {
    let Some(verb) = main_verb(lexemes).filter(|verb| verb.is_word("SELECT")) else {
        return false;
    };
    let is_at_verb_depth = |lexeme: &&Lexeme| lexeme.depth == verb.depth;
    let count = |word: &str| {
        let outer = lexemes.iter().filter(is_at_verb_depth);
        outer.filter(|lexeme| lexeme.is_word(word)).count()
    };
    let mut sources = lexemes
        .iter()
        .filter(is_at_verb_depth)
        .skip_while(|lexeme| !lexeme.is_word("FROM"))
        .take_while(|lexeme| !CLAUSES_AFTER_FROM.iter().any(|word| lexeme.is_word(word)));
    count("SELECT") == 1
        && count("FROM") == 1
        && !sources.any(|lexeme| lexeme.is_word("JOIN") || [",", "("].contains(&lexeme.text))
}

/// Un comentario ejecutable no empieza con un verbo, así que cae en escritura.
fn classify(lexemes: &[Lexeme], dialect: SqlDialect) -> StatementKind {
    if dialect == SqlDialect::Postgres && hides_a_write(lexemes) {
        return StatementKind::Write;
    }
    let verb = main_verb(lexemes).map(|verb| verb.text.to_ascii_uppercase());
    match verb.as_deref() {
        Some("SELECT" | "TABLE" | "VALUES") => StatementKind::Select,
        Some("SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN") => StatementKind::Listing,
        _ => StatementKind::Write,
    }
}

/// `PostgreSQL` admite escrituras dentro de un `WITH` o un `EXPLAIN ANALYZE`, y
/// `SELECT … INTO` crea una tabla.
fn hides_a_write(lexemes: &[Lexeme]) -> bool {
    let Some(first) = lexemes.iter().find(|lexeme| lexeme.text != "(") else {
        return false;
    };
    let has_word = |word: &str| lexemes.iter().any(|lexeme| lexeme.is_word(word));
    has_word("INTO")
        || (first.is_word("WITH") && writes_in_with(lexemes))
        || (first.is_word("EXPLAIN")
            && (has_word("ANALYZE") || has_word("ANALYSE"))
            && ROW_CHANGING_VERBS.iter().any(|verb| has_word(verb)))
}

/// Un verbo de escritura solo cuenta al empezar un paréntesis: `FOR UPDATE` no
/// escribe.
pub fn writes_in_with(lexemes: &[Lexeme]) -> bool {
    lexemes.windows(2).any(|pair| {
        pair[0].text == "(" && ROW_CHANGING_VERBS.iter().any(|verb| pair[1].is_word(verb))
    })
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
        Statement::parse(sql, SqlDialect::MySql).unwrap().kind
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
        assert!(Statement::parse(" ;\n", SqlDialect::MySql).is_err());
        assert!(Statement::parse("-- solo un comentario", SqlDialect::MySql).is_err());
    }

    #[test]
    fn paginates_only_selects_and_drops_what_follows_them() {
        for sql in ["SELECT ';'", "SELECT ';' -- fin", "SELECT ';'; /* fin */ ;"] {
            assert_eq!(
                Statement::parse(sql, SqlDialect::MySql)
                    .unwrap()
                    .page_sql(200, 201),
                "(\nSELECT ';'\n) LIMIT 201 OFFSET 200"
            );
        }
        assert_eq!(
            Statement::parse("SHOW TABLES;", SqlDialect::MySql)
                .unwrap()
                .page_sql(0, 201),
            "SHOW TABLES"
        );
    }

    #[test]
    fn recognizes_queries_over_a_single_table() {
        for (sql, expected) in [
            ("SELECT * FROM ventas.t AS x WHERE a IN (SELECT 1, 2)", true),
            ("SELECT extract(year FROM dia) FROM t LIMIT 1", true),
            ("SELECT 1", false),
            ("SELECT a.id, b.x FROM t a JOIN t b USING (id)", false),
            ("SELECT * FROM t a, t b", false),
            ("SELECT * FROM (SELECT 1) t", false),
            ("SELECT * FROM t UNION SELECT * FROM t", false),
        ] {
            let statement = Statement::parse(sql, SqlDialect::Postgres).unwrap();
            assert_eq!(statement.reads_one_table, expected, "{sql}");
        }
    }

    #[test]
    fn finds_writes_hidden_in_postgres_reads() {
        for (sql, kind) in [
            ("SELECT 1", StatementKind::Select),
            (
                "WITH a AS (SELECT 1) SELECT * FROM a FOR UPDATE",
                StatementKind::Select,
            ),
            ("EXPLAIN DELETE FROM t", StatementKind::Listing),
            ("EXPLAIN ANALYZE SELECT 1", StatementKind::Listing),
            ("EXPLAIN (ANALYZE) DELETE FROM t", StatementKind::Write),
            ("SELECT * INTO copia FROM t", StatementKind::Write),
            (
                "WITH a AS (DELETE FROM t RETURNING *) SELECT * FROM a",
                StatementKind::Write,
            ),
            ("DO $$ SELECT 1 $$", StatementKind::Write),
        ] {
            let statement = Statement::parse(sql, SqlDialect::Postgres).unwrap();
            assert_eq!(statement.kind, kind, "{sql}");
        }
    }
}
