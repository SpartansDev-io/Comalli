use super::lexer::{Lexeme, LexemeKind, SqlDialect, lex, lex_code};
use super::statement::{main_verb, writes_in_with};

const KEYWORDS: &str = "ADD ALL ALTER ANALYZE AND AS ASC BEGIN BETWEEN BY CALL CASE CHANGE CHECK \
    COLLATE COLUMN COMMIT CONSTRAINT CREATE CROSS CURRENT_DATE CURRENT_TIMESTAMP DATABASE DEFAULT \
    DELETE DESC DESCRIBE DISTINCT DROP DUPLICATE ELSE END EXCEPT EXISTS EXPLAIN FALSE FOR FOREIGN \
    FROM FULL FUNCTION GROUP HAVING IF IGNORE IN INDEX INNER INSERT ILIKE INTERSECT INTERVAL INTO IS JOIN \
    KEY LEFT LIKE LIMIT MODIFY NATURAL NOT NULL OFFSET ON OR ORDER OUTER OVER PARTITION PRIMARY \
    PROCEDURE RECURSIVE REFERENCES REGEXP RENAME REPLACE RETURNING RIGHT ROLLBACK SELECT SET SHOW START TABLE \
    TABLES THEN TRANSACTION TRIGGER TRUE TRUNCATE UNION UNIQUE UPDATE USE USING VALUES VIEW WHEN \
    WHERE WINDOW WITH";
const IMPLICIT_COMMIT_VERBS: [&str; 22] = [
    "ALTER",
    "ANALYZE",
    "BEGIN",
    "CACHE",
    "CHANGE",
    "CHECK",
    "CREATE",
    "DROP",
    "FLUSH",
    "GRANT",
    "INSTALL",
    "LOCK",
    "OPTIMIZE",
    "RENAME",
    "REPAIR",
    "RESET",
    "REVOKE",
    "START",
    "STOP",
    "TRUNCATE",
    "UNINSTALL",
    "UNLOCK",
];
const IMPLICIT_COMMIT_SETTINGS: [&str; 2] = ["AUTOCOMMIT", "PASSWORD"];
const CREDENTIAL_VERBS: [&str; 5] = ["ALTER", "CHANGE", "CREATE", "GRANT", "SET"];
const CREDENTIAL_WORDS: [&str; 4] = [
    "IDENTIFIED",
    "MASTER_PASSWORD",
    "PASSWORD",
    "SOURCE_PASSWORD",
];

/// Tramo de un texto en unidades UTF-16, las que usan los editores de AppKit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TextSpan {
    pub start: u32,
    pub length: u32,
    pub kind: SyntaxKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyntaxKind {
    Keyword,
    Text,
    Number,
    Comment,
    Identifier,
    Statement,
    /// El nombre de un campo en un JSON.
    Key,
    /// Llave o corchete de un JSON, según cuántos lo contienen.
    Bracket {
        level: u32,
    },
    UnmatchedBracket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum StatementRisk {
    None,
    /// Cambia filas: conviene ver cuántas antes de confirmar.
    ChangesRows,
    /// `UPDATE` o `DELETE` que afecta a toda la tabla.
    MissingWhere,
    /// Borra estructura o datos sin posibilidad de deshacer.
    Irreversible,
}

#[uniffi::export]
pub fn sql_keywords() -> Vec<String> {
    KEYWORDS.split_whitespace().map(str::to_owned).collect()
}

/// Los tramos sin color especial se omiten.
#[uniffi::export]
pub fn highlight_sql(text: &str, dialect: SqlDialect) -> Vec<TextSpan> {
    let mut converter = Utf16Converter::new(text);
    lex(text, dialect)
        .iter()
        .filter_map(|lexeme| {
            let kind = syntax_kind(lexeme)?;
            Some(converter.span(lexeme.start, lexeme.end(), kind))
        })
        .collect()
}

/// Cada sentencia sin su `;` ni los comentarios que la rodean.
#[uniffi::export]
pub fn split_sql(text: &str, dialect: SqlDialect) -> Vec<TextSpan> {
    let mut converter = Utf16Converter::new(text);
    lex_code(text, dialect)
        .split(|lexeme| lexeme.text == ";")
        .filter_map(|statement| Some((statement.first()?.start, statement.last()?.end())))
        .map(|(start, end)| converter.span(start, end, SyntaxKind::Statement))
        .collect()
}

#[uniffi::export]
pub fn sql_risk(text: &str, dialect: SqlDialect) -> StatementRisk {
    let lexemes = lex_code(text, dialect);
    let Some(verb) = main_verb(&lexemes) else {
        return StatementRisk::None;
    };
    if dialect == SqlDialect::Postgres && writes_in_with(&lexemes) {
        return StatementRisk::ChangesRows;
    }
    let has_word = |word: &str| {
        lexemes
            .iter()
            .any(|lexeme| lexeme.depth == verb.depth && lexeme.is_word(word))
    };
    match verb.text.to_ascii_uppercase().as_str() {
        "UPDATE" | "DELETE" if !has_word("WHERE") => StatementRisk::MissingWhere,
        "UPDATE" | "DELETE" | "MERGE" => StatementRisk::ChangesRows,
        "DROP" | "TRUNCATE" => StatementRisk::Irreversible,
        "ALTER" if has_word("DROP") => StatementRisk::Irreversible,
        _ => StatementRisk::None,
    }
}

/// `MySQL` confirma la transacción abierta antes de ejecutar estas sentencias.
/// `PostgreSQL` nunca lo hace.
#[uniffi::export]
pub fn sql_commits_implicitly(text: &str, dialect: SqlDialect) -> bool {
    if dialect == SqlDialect::Postgres {
        return false;
    }
    let lexemes = lex_code(text, dialect);
    let Some(verb) = main_verb(&lexemes) else {
        return false;
    };
    let sets_one_of = |settings: &[&str]| {
        lexemes
            .iter()
            .any(|lexeme| settings.iter().any(|setting| lexeme.is_word(setting)))
    };
    IMPLICIT_COMMIT_VERBS.iter().any(|word| verb.is_word(word))
        || (verb.is_word("SET") && sets_one_of(&IMPLICIT_COMMIT_SETTINGS))
}

/// Indica si guardar el texto en disco dejaría una contraseña a la vista, como
/// en `CREATE USER … IDENTIFIED BY`.
#[uniffi::export]
pub fn sql_mentions_credentials(text: &str, dialect: SqlDialect) -> bool {
    lex_code(text, dialect)
        .split(|lexeme| lexeme.text == ";")
        .any(sets_credentials)
}

fn sets_credentials(statement: &[Lexeme]) -> bool {
    let is_one_of = |lexeme: &Lexeme, words: &[&str]| words.iter().any(|word| lexeme.is_word(word));
    main_verb(statement).is_some_and(|verb| is_one_of(&verb, &CREDENTIAL_VERBS))
        && statement
            .iter()
            .any(|lexeme| is_one_of(lexeme, &CREDENTIAL_WORDS))
}

fn syntax_kind(lexeme: &Lexeme) -> Option<SyntaxKind> {
    match lexeme.kind {
        LexemeKind::Word => is_keyword(lexeme).then_some(SyntaxKind::Keyword),
        LexemeKind::Number => Some(SyntaxKind::Number),
        LexemeKind::Text => Some(SyntaxKind::Text),
        LexemeKind::QuotedIdentifier => Some(SyntaxKind::Identifier),
        LexemeKind::Comment => Some(SyntaxKind::Comment),
        LexemeKind::Symbol => None,
    }
}

fn is_keyword(lexeme: &Lexeme) -> bool {
    KEYWORDS
        .split_whitespace()
        .any(|keyword| lexeme.is_word(keyword))
}

/// Convierte posiciones en bytes recorriendo el texto una sola vez.
pub(super) struct Utf16Converter<'a> {
    text: &'a str,
    byte: usize,
    utf16: usize,
}

impl<'a> Utf16Converter<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            text,
            byte: 0,
            utf16: 0,
        }
    }

    /// Los tramos deben pedirse en orden.
    pub(super) fn span(&mut self, start: usize, end: usize, kind: SyntaxKind) -> TextSpan {
        let start = self.advance_to(start);
        let end = self.advance_to(end);
        TextSpan {
            start,
            length: end - start,
            kind,
        }
    }

    fn advance_to(&mut self, byte: usize) -> u32 {
        self.utf16 += self.text[self.byte..byte].encode_utf16().count();
        self.byte = byte;
        u32::try_from(self.utf16).unwrap_or(u32::MAX)
    }
}

/// Una sentencia o varias, con sangría y las palabras clave en mayúsculas.
#[uniffi::export]
pub fn format_sql(text: &str, dialect: SqlDialect) -> String {
    let options = sqlformat::FormatOptions {
        uppercase: Some(true),
        dialect: match dialect {
            SqlDialect::MySql => sqlformat::Dialect::Generic,
            SqlDialect::Postgres => sqlformat::Dialect::PostgreSql,
        },
        ..Default::default()
    };
    sqlformat::format(text, &sqlformat::QueryParams::None, &options)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MYSQL: SqlDialect = SqlDialect::MySql;

    fn slice(text: &str, span: TextSpan) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        let start = span.start as usize;
        String::from_utf16_lossy(&units[start..start + span.length as usize])
    }

    #[test]
    fn splits_statements_with_utf16_positions() {
        let text = "-- 🌮\nSELECT '🌮;ñ'; ;\nUPDATE t SET a = 1 -- fin";

        let statements: Vec<String> = split_sql(text, MYSQL)
            .into_iter()
            .map(|span| slice(text, span))
            .collect();

        assert_eq!(statements, ["SELECT '🌮;ñ'", "UPDATE t SET a = 1"]);
    }

    #[test]
    fn highlights_by_kind() {
        let text = "select `ñ`, 'x' from t -- fin";

        let spans: Vec<(String, SyntaxKind)> = highlight_sql(text, MYSQL)
            .into_iter()
            .map(|span| (slice(text, span), span.kind))
            .collect();

        assert_eq!(
            spans,
            [
                ("select".into(), SyntaxKind::Keyword),
                ("`ñ`".into(), SyntaxKind::Identifier),
                ("'x'".into(), SyntaxKind::Text),
                ("from".into(), SyntaxKind::Keyword),
                ("-- fin".into(), SyntaxKind::Comment),
            ]
        );
    }

    #[test]
    fn detects_statements_that_need_confirmation() {
        for (sql, risk) in [
            ("DELETE FROM t", StatementRisk::MissingWhere),
            (
                "UPDATE t SET a = (SELECT 1 FROM b WHERE c)",
                StatementRisk::MissingWhere,
            ),
            ("DELETE FROM t -- WHERE id = 1", StatementRisk::MissingWhere),
            ("DELETE FROM t WHERE id = 1", StatementRisk::ChangesRows),
            (
                "WITH x AS (SELECT 1) DELETE FROM t",
                StatementRisk::MissingWhere,
            ),
            ("truncate t", StatementRisk::Irreversible),
            ("ALTER TABLE t DROP COLUMN a", StatementRisk::Irreversible),
            ("ALTER TABLE t ADD a INT", StatementRisk::None),
            ("SELECT 1", StatementRisk::None),
        ] {
            assert_eq!(sql_risk(sql, MYSQL), risk, "{sql}");
        }
    }

    #[test]
    fn knows_what_commits_an_open_transaction() {
        for sql in [
            "begin",
            "CREATE TABLE t (a INT)",
            "SET autocommit = 1",
            "CHECK TABLE t",
            "SET PASSWORD = 'x'",
        ] {
            assert!(sql_commits_implicitly(sql, MYSQL), "{sql}");
        }
        for sql in ["UPDATE t SET a = 1", "SELECT 1", "SET @a = 1", "COMMIT"] {
            assert!(!sql_commits_implicitly(sql, MYSQL), "{sql}");
        }
    }

    #[test]
    fn recognizes_statements_with_credentials() {
        assert!(sql_mentions_credentials(
            "SELECT 1; create user ana identified by 'x'",
            MYSQL
        ));
        assert!(sql_mentions_credentials("SET PASSWORD = 'x'", MYSQL));
        assert!(!sql_mentions_credentials(
            "SELECT password FROM usuarios",
            MYSQL
        ));
    }

    #[test]
    fn follows_the_rules_of_postgres() {
        let dialect = SqlDialect::Postgres;
        let hidden = "WITH a AS (DELETE FROM t RETURNING *) SELECT * FROM a";
        assert_eq!(sql_risk(hidden, dialect), StatementRisk::ChangesRows);
        assert_eq!(split_sql("DO $$ a; b $$; SELECT 1", dialect).len(), 2);
        assert!(!sql_commits_implicitly("CREATE TABLE t (a INT)", dialect));
        assert!(sql_mentions_credentials(
            "ALTER ROLE ana PASSWORD 'x'",
            dialect
        ));
    }
}
