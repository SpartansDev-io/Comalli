use std::fmt::Write;

use super::lexer::SqlDialect;

/// Tabla de la que salió un resultado, si sus celdas se pueden editar.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditableTable {
    pub database: String,
    /// Solo en `PostgreSQL`.
    pub schema: Option<String>,
    pub name: String,
    /// Una por columna del resultado, en el mismo orden.
    pub columns: Vec<EditableColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditableColumn {
    /// Nombre en la tabla, sin el alias de la consulta.
    pub name: String,
    pub is_primary_key: bool,
    /// Se muestra en hexadecimal, así que no se puede editar como texto.
    pub is_binary: bool,
    pub is_json: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CellValue {
    pub column: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct RowEdit {
    pub dialect: SqlDialect,
    pub table: EditableTable,
    pub changes: Vec<CellValue>,
    /// Los valores de toda la clave primaria, que identifican la fila.
    pub key: Vec<CellValue>,
}

/// El SQL que se muestra antes de aplicar es el mismo que se ejecuta.
#[uniffi::export]
pub fn update_row_sql(edit: &RowEdit) -> String {
    let dialect = edit.dialect;
    let assignments = |cells: &[CellValue]| -> Vec<String> {
        cells.iter().map(|cell| assignment(cell, dialect)).collect()
    };
    let table = &edit.table;
    // Una conexión de PostgreSQL solo alcanza su propia base.
    let container = match dialect {
        SqlDialect::MySql => Some(&table.database),
        SqlDialect::Postgres => table.schema.as_ref(),
    };
    let container = container.map_or_else(String::new, |name| identifier(name, dialect) + ".");
    let limit = match dialect {
        SqlDialect::MySql => " LIMIT 1",
        SqlDialect::Postgres => "",
    };
    format!(
        "UPDATE {container}{} SET {} WHERE {}{limit}",
        identifier(&table.name, dialect),
        assignments(&edit.changes).join(", "),
        assignments(&edit.key).join(" AND "),
    )
}

fn assignment(cell: &CellValue, dialect: SqlDialect) -> String {
    let value = cell
        .value
        .as_deref()
        .map_or_else(|| "NULL".into(), |text| literal(text, dialect));
    format!("{} = {value}", identifier(&cell.column, dialect))
}

pub fn identifier(name: &str, dialect: SqlDialect) -> String {
    let quote = match dialect {
        SqlDialect::MySql => "`",
        SqlDialect::Postgres => "\"",
    };
    format!("{quote}{}{quote}", name.replace(quote, &quote.repeat(2)))
}

/// El significado de `\` depende de la configuración del servidor, así que un
/// texto que lo contenga se escribe de una forma que no depende de ella.
fn literal(text: &str, dialect: SqlDialect) -> String {
    let quoted = text.replace('\'', "''");
    if !text.contains('\\') {
        return format!("'{quoted}'");
    }
    if dialect == SqlDialect::Postgres {
        return format!("E'{}'", quoted.replace('\\', r"\\"));
    }
    text.bytes()
        .fold(String::from("_utf8mb4 0x"), |mut hex, byte| {
            // Escribir en un `String` no puede fallar.
            let _ = write!(hex, "{byte:02X}");
            hex
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(column: &str, value: Option<&str>) -> CellValue {
        CellValue {
            column: column.into(),
            value: value.map(str::to_owned),
        }
    }

    fn sql(change: CellValue, key: Vec<CellValue>) -> String {
        update_row_sql(&RowEdit {
            dialect: SqlDialect::MySql,
            table: EditableTable {
                database: "tienda".into(),
                schema: None,
                name: "a`b".into(),
                columns: vec![],
            },
            changes: vec![change],
            key,
        })
    }

    #[test]
    fn escapes_values_and_names() {
        assert_eq!(
            sql(cell("nota", Some("d'or")), vec![cell("id", Some("7"))]),
            "UPDATE `tienda`.`a``b` SET `nota` = 'd''or' WHERE `id` = '7' LIMIT 1"
        );
        assert_eq!(
            sql(
                cell("nota", None),
                vec![cell("a", Some("1")), cell("b", Some("\\"))]
            ),
            "UPDATE `tienda`.`a``b` SET `nota` = NULL WHERE `a` = '1' AND `b` = _utf8mb4 0x5C LIMIT 1"
        );
    }

    #[test]
    fn writes_names_and_texts_for_postgres() {
        let edit = RowEdit {
            dialect: SqlDialect::Postgres,
            table: EditableTable {
                database: "tienda".into(),
                schema: Some("ventas".into()),
                name: "a\"b".into(),
                columns: vec![],
            },
            changes: vec![cell("nota", Some(r"d'\")), cell("b", None)],
            key: vec![cell("id", Some("7"))],
        };
        assert_eq!(
            update_row_sql(&edit),
            r#"UPDATE "ventas"."a""b" SET "nota" = E'd''\\', "b" = NULL WHERE "id" = '7'"#
        );
    }
}
