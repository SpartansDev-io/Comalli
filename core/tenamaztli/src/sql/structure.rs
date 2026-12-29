//! Sentencias que cambian la estructura, y lectura de la que escribe `MySQL`.

use super::edit::identifier;
use super::lexer::{Lexeme, LexemeKind, SqlDialect, lex};
use crate::structure::{
    ColumnDefinition, DatabaseObject, ForeignKey, ObjectKind, TableChange, TablePath,
};

/// Donde termina el tipo de una columna en `SHOW CREATE TABLE`.
const ATTRIBUTES: [&str; 6] = ["NOT", "NULL", "DEFAULT", "ON", "AUTO_INCREMENT", "COMMENT"];
const EXTRA_ATTRIBUTES: [&str; 3] = ["ON", "AUTO_INCREMENT", "COMMENT"];

/// `MySQL` los reúne en un solo `ALTER TABLE`, que se aplica completo o nada.
#[uniffi::export]
pub fn table_change_sql(
    table: &TablePath,
    changes: &[TableChange],
    dialect: SqlDialect,
) -> Vec<String> {
    let path = table.sql(dialect);
    match dialect {
        SqlDialect::MySql if changes.is_empty() => Vec::new(),
        SqlDialect::MySql => {
            let clauses: Vec<String> = changes
                .iter()
                .map(|change| mysql_clause(table, change))
                .collect();
            vec![format!("ALTER TABLE {path}\n  {}", clauses.join(",\n  "))]
        }
        // El nombre nuevo va al final: las demás usan el anterior.
        SqlDialect::Postgres => {
            let (renames, others): (Vec<_>, Vec<_>) = changes
                .iter()
                .partition(|change| matches!(change, TableChange::Rename { .. }));
            let ordered = others.into_iter().chain(renames);
            ordered
                .flat_map(|change| postgres_statements(&path, table, change))
                .collect()
        }
    }
}

fn mysql_clause(table: &TablePath, change: &TableChange) -> String {
    let dialect = SqlDialect::MySql;
    let name = |name: &str| identifier(name, dialect);
    match change {
        TableChange::Rename { name } => {
            let renamed = TablePath {
                name: name.clone(),
                ..table.clone()
            };
            format!("RENAME TO {}", renamed.sql(dialect))
        }
        TableChange::AddColumn { column } => format!("ADD COLUMN {}", mysql_column(column)),
        TableChange::ChangeColumn { original, edited } => format!(
            "CHANGE COLUMN {} {}",
            name(&original.name),
            mysql_column(edited)
        ),
        TableChange::DropColumn { name: column } => format!("DROP COLUMN {}", name(column)),
        TableChange::AddIndex { index } => {
            let unique = if index.is_unique { "UNIQUE " } else { "" };
            format!(
                "ADD {unique}INDEX {} ({})",
                name(&index.name),
                names(&index.columns, dialect)
            )
        }
        TableChange::DropIndex { index } => format!("DROP INDEX {}", name(&index.name)),
        TableChange::AddForeignKey { key } => format!("ADD {}", foreign_key(key, dialect)),
        TableChange::DropForeignKey { name: key } => format!("DROP FOREIGN KEY {}", name(key)),
    }
}

/// La misma forma en que `MySQL` la escribe, para no perder lo que no se edita.
fn mysql_column(column: &ColumnDefinition) -> String {
    let mut sql = format!(
        "{} {} {}",
        identifier(&column.name, SqlDialect::MySql),
        column.data_type,
        if column.is_nullable {
            "NULL"
        } else {
            "NOT NULL"
        }
    );
    if let Some(default) = &column.default_value {
        sql.push_str(" DEFAULT ");
        sql.push_str(default);
    }
    if !column.extra.is_empty() {
        sql.push(' ');
        sql.push_str(&column.extra);
    }
    sql
}

fn postgres_statements(path: &str, table: &TablePath, change: &TableChange) -> Vec<String> {
    let dialect = SqlDialect::Postgres;
    let name = |name: &str| identifier(name, dialect);
    let alter = |clause: String| vec![format!("ALTER TABLE {path} {clause}")];
    match change {
        TableChange::Rename { name: new } => alter(format!("RENAME TO {}", name(new))),
        TableChange::AddColumn { column } => {
            let mut clause = format!("ADD COLUMN {} {}", name(&column.name), column.data_type);
            if !column.is_nullable {
                clause.push_str(" NOT NULL");
            }
            if let Some(default) = &column.default_value {
                clause.push_str(" DEFAULT ");
                clause.push_str(default);
            }
            alter(clause)
        }
        TableChange::ChangeColumn { original, edited } => postgres_column(path, original, edited),
        TableChange::DropColumn { name: column } => alter(format!("DROP COLUMN {}", name(column))),
        TableChange::AddIndex { index } => {
            let unique = if index.is_unique { "UNIQUE " } else { "" };
            vec![format!(
                "CREATE {unique}INDEX {} ON {path} ({})",
                name(&index.name),
                names(&index.columns, dialect)
            )]
        }
        TableChange::DropIndex { index } if index.is_constraint => {
            alter(format!("DROP CONSTRAINT {}", name(&index.name)))
        }
        TableChange::DropIndex { index } => {
            let index = TablePath {
                name: index.name.clone(),
                ..table.clone()
            };
            vec![format!("DROP INDEX {}", index.sql(dialect))]
        }
        TableChange::AddForeignKey { key } => alter(format!("ADD {}", foreign_key(key, dialect))),
        TableChange::DropForeignKey { name: key } => {
            alter(format!("DROP CONSTRAINT {}", name(key)))
        }
    }
}

/// Solo lo que cambió. El nombre va al final por la misma razón que el de la
/// tabla.
fn postgres_column(
    path: &str,
    original: &ColumnDefinition,
    edited: &ColumnDefinition,
) -> Vec<String> {
    let name = |name: &str| identifier(name, SqlDialect::Postgres);
    let column = name(&original.name);
    let mut clauses = Vec::new();
    if original.data_type != edited.data_type {
        let kind = &edited.data_type;
        clauses.push(format!(
            "ALTER COLUMN {column} TYPE {kind} USING {column}::{kind}"
        ));
    }
    if original.is_nullable != edited.is_nullable {
        let action = if edited.is_nullable { "DROP" } else { "SET" };
        clauses.push(format!("ALTER COLUMN {column} {action} NOT NULL"));
    }
    if original.default_value != edited.default_value {
        clauses.push(match &edited.default_value {
            Some(default) => format!("ALTER COLUMN {column} SET DEFAULT {default}"),
            None => format!("ALTER COLUMN {column} DROP DEFAULT"),
        });
    }
    if original.name != edited.name {
        clauses.push(format!("RENAME COLUMN {column} TO {}", name(&edited.name)));
    }
    clauses
        .into_iter()
        .map(|clause| format!("ALTER TABLE {path} {clause}"))
        .collect()
}

fn foreign_key(key: &ForeignKey, dialect: SqlDialect) -> String {
    format!(
        "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}) ON DELETE {}",
        identifier(&key.name, dialect),
        names(&key.columns, dialect),
        key.table.sql(dialect),
        names(&key.referenced_columns, dialect),
        key.on_delete
    )
}

fn names(columns: &[String], dialect: SqlDialect) -> String {
    let names: Vec<String> = columns
        .iter()
        .map(|column| identifier(column, dialect))
        .collect();
    names.join(", ")
}

/// Cambia el código de un objeto. `PostgreSQL` reemplaza las funciones y vistas
/// sin borrarlas, lo que conserva sus permisos.
#[uniffi::export]
pub fn replace_object_sql(
    object: &DatabaseObject,
    database: &str,
    definition: String,
    dialect: SqlDialect,
) -> Vec<String> {
    if dialect == SqlDialect::Postgres && object.kind != ObjectKind::Trigger {
        vec![definition]
    } else {
        vec![drop_object_sql(object, database, dialect), definition]
    }
}

#[uniffi::export]
pub fn drop_object_sql(object: &DatabaseObject, database: &str, dialect: SqlDialect) -> String {
    let keyword = object.kind.keyword();
    let path = |name: &str| {
        let path = TablePath {
            database: database.to_owned(),
            schema: object.schema.clone(),
            name: name.to_owned(),
        };
        path.sql(dialect)
    };
    match (dialect, &object.table, &object.arguments) {
        (SqlDialect::Postgres, Some(table), _) => {
            let name = identifier(&object.name, dialect);
            format!("DROP {keyword} {name} ON {}", path(table))
        }
        (SqlDialect::Postgres, _, Some(arguments)) => {
            format!("DROP {keyword} {}({arguments})", path(&object.name))
        }
        _ => format!("DROP {keyword} {}", path(&object.name)),
    }
}

/// Las columnas de un `SHOW CREATE TABLE`, con todos sus atributos.
pub fn mysql_columns(definition: &str) -> Vec<ColumnDefinition> {
    let lexemes = lex(definition, SqlDialect::MySql);
    let body: Vec<Lexeme> = lexemes
        .into_iter()
        .skip_while(|lexeme| lexeme.text != "(")
        .skip(1)
        .take_while(|lexeme| lexeme.depth > 0)
        .collect();
    body.split(|lexeme| lexeme.depth == 1 && lexeme.text == ",")
        .filter_map(|item| mysql_column_definition(definition, item))
        .collect()
}

fn mysql_column_definition(sql: &str, item: &[Lexeme]) -> Option<ColumnDefinition> {
    // Un acento grave dentro del nombre lo parte en dos lexemas seguidos.
    let name_length = item
        .iter()
        .take_while(|lexeme| lexeme.kind == LexemeKind::QuotedIdentifier)
        .count();
    let (name, rest) = item.split_at(name_length);
    let quoted = &sql[name.first()?.start..name.last()?.end()];
    let end = rest.last()?.end();
    // Un comentario ejecutable, como `/*!80023 INVISIBLE */`, también es extra.
    let is_extra = |lexeme: &Lexeme| lexeme.text == "/" || is_any(lexeme, &EXTRA_ATTRIBUTES);
    let find = |start: usize, matches: &dyn Fn(&Lexeme) -> bool| {
        let mut later = rest.iter().enumerate().skip(start);
        later
            .find(|(_, lexeme)| lexeme.depth == 1 && matches(lexeme))
            .map_or(rest.len(), |(index, _)| index)
    };
    let offset = |index: usize| rest.get(index).map_or(end, |lexeme| lexeme.start);
    let type_end = find(0, &|lexeme| {
        lexeme.text == "/" || is_any(lexeme, &ATTRIBUTES)
    });
    let default = find(type_end, &|lexeme| lexeme.is_word("DEFAULT"));
    let extra = find(type_end, &is_extra);
    let default_value = (default < extra).then(|| {
        let extra = find(default + 2, &is_extra);
        sql[offset(default + 1)..offset(extra)].trim().to_owned()
    });
    Some(ColumnDefinition {
        name: quoted[1..quoted.len() - 1].replace("``", "`"),
        data_type: sql[offset(0)..offset(type_end)].trim().to_owned(),
        is_nullable: find(type_end, &|lexeme| lexeme.is_word("NOT")) >= extra.min(default),
        default_value: default_value.filter(|value| value != "NULL"),
        extra: sql[offset(extra)..end].trim().to_owned(),
    })
}

fn is_any(lexeme: &Lexeme, words: &[&str]) -> bool {
    words.iter().any(|word| lexeme.is_word(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, data_type: &str) -> ColumnDefinition {
        ColumnDefinition {
            name: name.into(),
            data_type: data_type.into(),
            is_nullable: true,
            default_value: None,
            extra: String::new(),
        }
    }

    fn table() -> TablePath {
        TablePath {
            database: "tienda".into(),
            schema: Some("ventas".into()),
            name: "t".into(),
        }
    }

    #[test]
    fn reads_and_rewrites_every_mysql_attribute() {
        let columns = [
            "`id` int unsigned NOT NULL AUTO_INCREMENT",
            "`a``b` varchar(20) COLLATE utf8mb4_bin NOT NULL DEFAULT 'x, NOT' COMMENT 'nota, (1)'",
            "`t` timestamp NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP",
            "`e` enum('a','b') NULL",
            "`g` int GENERATED ALWAYS AS ((`id` + 1)) VIRTUAL NOT NULL",
        ];
        let sql = format!(
            "CREATE TABLE `t` (\n  {},\n  PRIMARY KEY (`id`)\n) ENGINE=InnoDB",
            columns.join(",\n  ")
        );

        let read = mysql_columns(&sql);

        assert_eq!(
            read.iter().map(mysql_column).collect::<Vec<_>>(),
            columns.to_vec()
        );
        assert_eq!(read[1].default_value.as_deref(), Some("'x, NOT'"));
        assert_eq!(read[1].extra, "COMMENT 'nota, (1)'");
    }

    #[test]
    fn mysql_applies_everything_in_one_statement() {
        let changes = [
            TableChange::AddColumn {
                column: column("n", "int"),
            },
            TableChange::DropColumn { name: "v".into() },
        ];
        assert_eq!(
            table_change_sql(&table(), &changes, SqlDialect::MySql),
            ["ALTER TABLE `tienda`.`t`\n  ADD COLUMN `n` int NULL,\n  DROP COLUMN `v`"]
        );
    }

    #[test]
    fn postgres_changes_only_what_differs_and_renames_last() {
        let edited = ColumnDefinition {
            is_nullable: false,
            ..column("b", "bigint")
        };
        let changes = [
            TableChange::Rename { name: "u".into() },
            TableChange::ChangeColumn {
                original: column("a", "integer"),
                edited,
            },
        ];
        assert_eq!(
            table_change_sql(&table(), &changes, SqlDialect::Postgres),
            [
                r#"ALTER TABLE "ventas"."t" ALTER COLUMN "a" TYPE bigint USING "a"::bigint"#,
                r#"ALTER TABLE "ventas"."t" ALTER COLUMN "a" SET NOT NULL"#,
                r#"ALTER TABLE "ventas"."t" RENAME COLUMN "a" TO "b""#,
                r#"ALTER TABLE "ventas"."t" RENAME TO "u""#,
            ]
        );
    }

    #[test]
    fn drops_each_kind_of_object() {
        let object = |kind, table: Option<&str>, arguments: Option<&str>| DatabaseObject {
            kind,
            schema: Some("s".into()),
            name: "x".into(),
            table: table.map(str::to_owned),
            arguments: arguments.map(str::to_owned),
        };
        let trigger = object(ObjectKind::Trigger, Some("t"), None);
        assert_eq!(
            drop_object_sql(&trigger, "d", SqlDialect::Postgres),
            r#"DROP TRIGGER "x" ON "s"."t""#
        );
        assert_eq!(
            drop_object_sql(&trigger, "d", SqlDialect::MySql),
            "DROP TRIGGER `d`.`x`"
        );
        let function = object(ObjectKind::Function, None, Some("a integer"));
        assert_eq!(
            drop_object_sql(&function, "d", SqlDialect::Postgres),
            r#"DROP FUNCTION "s"."x"(a integer)"#
        );
    }
}
