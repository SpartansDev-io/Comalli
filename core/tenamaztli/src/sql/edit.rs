use std::fmt::Write;

/// Tabla de la que salió un resultado, si sus celdas se pueden editar.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditableTable {
    pub database: String,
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
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CellValue {
    pub column: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CellEdit {
    pub database: String,
    pub table: String,
    pub change: CellValue,
    /// Los valores de toda la clave primaria, que identifican la fila.
    pub key: Vec<CellValue>,
}

/// El SQL que se muestra antes de aplicar es el mismo que se ejecuta.
#[uniffi::export]
pub fn update_cell_sql(edit: &CellEdit) -> String {
    let key: Vec<String> = edit.key.iter().map(assignment).collect();
    format!(
        "UPDATE {}.{} SET {} WHERE {} LIMIT 1",
        identifier(&edit.database),
        identifier(&edit.table),
        assignment(&edit.change),
        key.join(" AND "),
    )
}

fn assignment(cell: &CellValue) -> String {
    let value = cell.value.as_deref().map_or_else(|| "NULL".into(), literal);
    format!("{} = {value}", identifier(&cell.column))
}

pub fn identifier(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// El significado de `\` depende del modo del servidor (`NO_BACKSLASH_ESCAPES`),
/// así que un texto que lo contenga viaja en hexadecimal.
fn literal(text: &str) -> String {
    if !text.contains('\\') {
        return format!("'{}'", text.replace('\'', "''"));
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
        update_cell_sql(&CellEdit {
            database: "tienda".into(),
            table: "a`b".into(),
            change,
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
}
