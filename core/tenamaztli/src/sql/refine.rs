use super::edit::{identifier, literal};
use super::lexer::{Lexeme, LexemeKind, SqlDialect, lex_code};
use super::statement::{Statement, StatementKind, main_verb};
use crate::error::{ConnectionError, Result};
use crate::query::{CellFilter, FilterOperator, Refinement};

/// Después de cualquiera de estas, una condición ya no se aplicaría a las filas
/// que se ven: hay que envolver la consulta.
const CLAUSES_THAT_NEED_WRAPPING: [&str; 12] = [
    "GROUP",
    "HAVING",
    "WINDOW",
    "LIMIT",
    "OFFSET",
    "FETCH",
    "FOR",
    "LOCK",
    "INTO",
    "UNION",
    "INTERSECT",
    "EXCEPT",
];

/// Filtra y ordena en el servidor, sobre todo el resultado y no solo la página.
/// Si puede, añade las cláusulas a la consulta: así el servidor aprovecha los
/// índices y el resultado se sigue pudiendo editar.
pub fn refine_sql(sql: &str, dialect: SqlDialect, refinement: &Refinement) -> Result<String> {
    if refinement.is_empty() {
        return Ok(sql.to_owned());
    }
    let statement = Statement::parse(sql, dialect)?;
    if statement.kind != StatementKind::Select {
        return Err(ConnectionError::InvalidQuery {
            detail: "solo se puede filtrar u ordenar el resultado de un SELECT".into(),
        });
    }
    let text = statement.text();
    let conditions: Vec<String> = refinement
        .filters
        .iter()
        .map(|filter| condition(filter, dialect))
        .collect();
    let order = refinement.sort.as_ref().map(|sort| {
        let direction = if sort.is_descending { " DESC" } else { "" };
        format!("ORDER BY {}{direction}", identifier(&sort.column, dialect))
    });
    let parts = if statement.reads_one_table {
        Parts::of(text, dialect)
    } else {
        None
    };
    Ok(parts
        .unwrap_or_else(|| Parts::wrapping(text))
        .join(conditions, order))
}

/// Falso en lo que no se puede filtrar ni ordenar, como `SHOW TABLES`.
#[uniffi::export]
pub fn can_refine_sql(text: &str, dialect: SqlDialect) -> bool {
    Statement::parse(text, dialect).is_ok_and(|statement| statement.kind == StatementKind::Select)
}

struct Parts {
    head: String,
    condition: Option<String>,
    order: Option<String>,
}

impl Parts {
    fn wrapping(text: &str) -> Self {
        Self {
            head: format!("SELECT * FROM (\n{text}\n) AS filtrado"),
            condition: None,
            order: None,
        }
    }

    fn of(text: &str, dialect: SqlDialect) -> Option<Self> {
        let lexemes = lex_code(text, dialect);
        let is_plain = lexemes.first()?.is_word("SELECT") && main_verb(&lexemes)?.depth == 0;
        let outer: Vec<&Lexeme> = lexemes.iter().filter(|lexeme| lexeme.depth == 0).collect();
        let needs_wrapping = outer.iter().any(|lexeme| {
            CLAUSES_THAT_NEED_WRAPPING
                .iter()
                .any(|word| lexeme.is_word(word))
        });
        if !is_plain || needs_wrapping || !selects_plain_columns(&outer) {
            return None;
        }
        let position = |word: &str| {
            let found = outer.iter().find(|lexeme| lexeme.is_word(word));
            found.map(|lexeme| lexeme.start)
        };
        let order = position("ORDER");
        let filter = position("WHERE");
        let body_end = order.unwrap_or(text.len());
        Some(Self {
            head: text[..filter.unwrap_or(body_end)].trim_end().to_owned(),
            condition: filter.map(|start| text[start + "WHERE".len()..body_end].trim().to_owned()),
            order: order.map(|start| text[start..].to_owned()),
        })
    }

    /// Los saltos de línea cierran un posible comentario `--`.
    fn join(self, conditions: Vec<String>, order: Option<String>) -> String {
        let previous = self.condition.map(|condition| format!("({condition}\n)"));
        let conditions: Vec<String> = previous.into_iter().chain(conditions).collect();
        let mut sql = self.head;
        if !conditions.is_empty() {
            sql.push_str("\nWHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        if let Some(order) = order.or(self.order) {
            sql.push('\n');
            sql.push_str(&order);
        }
        sql
    }
}

/// Un alias o una expresión no se puede usar en `WHERE`. Dos palabras seguidas
/// son un alias o un `DISTINCT`.
fn selects_plain_columns(outer: &[&Lexeme]) -> bool {
    let list: Vec<&&Lexeme> = outer
        .iter()
        .skip(1)
        .take_while(|lexeme| !lexeme.is_word("FROM"))
        .collect();
    let is_name =
        |lexeme: &Lexeme| [LexemeKind::Word, LexemeKind::QuotedIdentifier].contains(&lexeme.kind);
    list.iter()
        .all(|lexeme| is_name(lexeme) || [",", ".", "*"].contains(&lexeme.text))
        && !list
            .windows(2)
            .any(|pair| is_name(pair[0]) && is_name(pair[1]))
}

fn condition(filter: &CellFilter, dialect: SqlDialect) -> String {
    let column = identifier(&filter.column, dialect);
    let Some(text) = &filter.value else {
        return match filter.operator {
            FilterOperator::Differs => format!("{column} IS NOT NULL"),
            _ => format!("{column} IS NULL"),
        };
    };
    let value = literal(text, dialect);
    match (filter.operator, dialect) {
        (FilterOperator::Equals, _) => format!("{column} = {value}"),
        (FilterOperator::AtLeast, _) => format!("{column} >= {value}"),
        (FilterOperator::AtMost, _) => format!("{column} <= {value}"),
        // Con solo `<>` desaparecerían también las filas en NULL.
        (FilterOperator::Differs, _) => format!("({column} <> {value} OR {column} IS NULL)"),
        // A diferencia de `LIKE`, no hay comodines que escapar.
        (FilterOperator::Contains, SqlDialect::MySql) => format!("LOCATE({value}, {column}) > 0"),
        (FilterOperator::Contains, SqlDialect::Postgres) => {
            format!("strpos(lower({column}::text), lower({value})) > 0")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::ColumnSort;

    fn filter(column: &str, operator: FilterOperator, value: Option<&str>) -> CellFilter {
        CellFilter {
            column: column.into(),
            operator,
            value: value.map(str::to_owned),
        }
    }

    fn refined(sql: &str) -> String {
        let refinement = Refinement {
            filters: vec![filter("a", FilterOperator::Equals, Some("1"))],
            sort: Some(ColumnSort {
                column: "b".into(),
                is_descending: true,
            }),
        };
        refine_sql(sql, SqlDialect::Postgres, &refinement).unwrap()
    }

    #[test]
    fn adds_to_simple_queries_so_they_stay_editable() {
        assert_eq!(
            refined("SELECT * FROM t;"),
            "SELECT * FROM t\nWHERE \"a\" = '1'\nORDER BY \"b\" DESC"
        );
        assert_eq!(
            refined("SELECT a, t.\"b\" FROM t WHERE x OR y -- nota\nORDER BY a"),
            "SELECT a, t.\"b\" FROM t\nWHERE (x OR y -- nota\n) AND \"a\" = '1'\nORDER BY \"b\" DESC"
        );
    }

    #[test]
    fn wraps_everything_else() {
        for sql in [
            "SELECT * FROM t LIMIT 5",
            "SELECT a, count(*) FROM t GROUP BY a",
            "SELECT DISTINCT a FROM t",
            "SELECT a b FROM t",
            "SELECT * FROM t JOIN u USING (a)",
            "SELECT 1 AS a UNION SELECT 2",
            "WITH x AS (SELECT 1 AS a) SELECT a FROM x",
        ] {
            assert!(
                refined(sql).starts_with(&format!("SELECT * FROM (\n{sql}\n)")),
                "{sql}"
            );
        }
    }

    #[test]
    fn differs_keeps_null_rows() {
        let refinement = Refinement {
            filters: vec![
                filter("a", FilterOperator::Differs, Some("1")),
                filter("b", FilterOperator::Differs, None),
            ],
            sort: None,
        };
        assert_eq!(
            refine_sql("SELECT * FROM t", SqlDialect::MySql, &refinement).unwrap(),
            "SELECT * FROM t\nWHERE (`a` <> '1' OR `a` IS NULL) AND `b` IS NOT NULL"
        );
        assert!(refine_sql("SHOW TABLES", SqlDialect::MySql, &refinement).is_err());
        assert!(!can_refine_sql("DELETE FROM t", SqlDialect::MySql));
    }
}
