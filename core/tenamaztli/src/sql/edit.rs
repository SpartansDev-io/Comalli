use std::fmt::Write;

use super::lexer::SqlDialect;
use crate::schema::ColumnReference;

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
    format!(
        "UPDATE {} SET {} WHERE {}",
        table_path(&edit.table, edit.dialect),
        assignments(&edit.changes, edit.dialect).join(", "),
        row_condition(&edit.key, edit.dialect),
    )
}

#[uniffi::export]
pub fn delete_row_sql(table: &EditableTable, key: &[CellValue], dialect: SqlDialect) -> String {
    format!(
        "DELETE FROM {} WHERE {}",
        table_path(table, dialect),
        row_condition(key, dialect)
    )
}

/// Las columnas que no se dan toman su valor por defecto.
#[uniffi::export]
pub fn insert_row_sql(table: &EditableTable, values: &[CellValue], dialect: SqlDialect) -> String {
    let path = table_path(table, dialect);
    if values.is_empty() && dialect == SqlDialect::Postgres {
        return format!("INSERT INTO {path} DEFAULT VALUES");
    }
    let columns: Vec<String> = values
        .iter()
        .map(|cell| identifier(&cell.column, dialect))
        .collect();
    let values: Vec<String> = values
        .iter()
        .map(|cell| cell_literal(cell, dialect))
        .collect();
    format!(
        "INSERT INTO {path} ({}) VALUES ({})",
        columns.join(", "),
        values.join(", ")
    )
}

/// La fila a la que apunta una llave foránea.
#[uniffi::export]
pub fn lookup_sql(reference: &ColumnReference, value: &str, dialect: SqlDialect) -> String {
    let schema = reference
        .schema
        .as_ref()
        .map_or_else(String::new, |schema| identifier(schema, dialect) + ".");
    format!(
        "SELECT * FROM {schema}{} WHERE {} = {}",
        identifier(&reference.table, dialect),
        identifier(&reference.column, dialect),
        literal(value, dialect)
    )
}

fn table_path(table: &EditableTable, dialect: SqlDialect) -> String {
    // Una conexión de PostgreSQL solo alcanza su propia base.
    let container = match dialect {
        SqlDialect::MySql => Some(&table.database),
        SqlDialect::Postgres => table.schema.as_ref(),
    };
    let container = container.map_or_else(String::new, |name| identifier(name, dialect) + ".");
    container + &identifier(&table.name, dialect)
}

fn row_condition(key: &[CellValue], dialect: SqlDialect) -> String {
    let limit = match dialect {
        SqlDialect::MySql => " LIMIT 1",
        SqlDialect::Postgres => "",
    };
    assignments(key, dialect).join(" AND ") + limit
}

fn assignments(cells: &[CellValue], dialect: SqlDialect) -> Vec<String> {
    cells.iter().map(|cell| assignment(cell, dialect)).collect()
}

fn cell_literal(cell: &CellValue, dialect: SqlDialect) -> String {
    let value = cell.value.as_deref();
    value.map_or_else(|| "NULL".into(), |text| literal(text, dialect))
}

fn assignment(cell: &CellValue, dialect: SqlDialect) -> String {
    let value = cell_literal(cell, dialect);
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
pub fn literal(text: &str, dialect: SqlDialect) -> String {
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
    fn writes_new_and_deleted_rows() {
        let table = EditableTable {
            database: "tienda".into(),
            schema: Some("ventas".into()),
            name: "t".into(),
            columns: vec![],
        };
        let values = [cell("a", Some("1")), cell("b", None)];
        assert_eq!(
            insert_row_sql(&table, &values, SqlDialect::MySql),
            "INSERT INTO `tienda`.`t` (`a`, `b`) VALUES ('1', NULL)"
        );
        assert_eq!(
            insert_row_sql(&table, &[], SqlDialect::Postgres),
            "INSERT INTO \"ventas\".\"t\" DEFAULT VALUES"
        );
        assert_eq!(
            delete_row_sql(&table, &values[..1], SqlDialect::Postgres),
            "DELETE FROM \"ventas\".\"t\" WHERE \"a\" = '1'"
        );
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
