use serde_json::{Map, Value};

use super::edit::CellValue;
use super::lexer::SqlDialect;
use crate::error::{ConnectionError, Result};

/// Columnas que cambian entre dos versiones de una fila escrita como JSON.
#[uniffi::export]
pub fn row_json_changes(
    original: &str,
    edited: &str,
    json_columns: &[String],
    dialect: SqlDialect,
) -> Result<Vec<CellValue>> {
    let original = parse_row(original)?;
    let edited = parse_row(edited)?;
    if let Some(name) = original.keys().find(|name| !edited.contains_key(*name)) {
        return Err(invalid(format!("falta la columna «{name}»")));
    }
    if let Some(name) = edited.keys().find(|name| !original.contains_key(*name)) {
        return Err(invalid(format!("la columna «{name}» no existe")));
    }
    let changed = edited
        .into_iter()
        .filter(|(name, value)| original.get(name) != Some(value));
    Ok(changed
        .map(|(column, value)| {
            let is_json = json_columns.contains(&column);
            let value = column_text(value, is_json, dialect);
            CellValue { column, value }
        })
        .collect())
}

/// Dice dónde está el error, si lo hay.
#[uniffi::export]
pub fn validate_json(text: &str) -> Result<()> {
    parse(text).map(drop)
}

#[uniffi::export]
pub fn format_json(text: &str) -> Result<String> {
    Ok(format!("{:#}", parse(text)?))
}

/// Copia de una fila para crear otra: vacía las columnas que no se pueden repetir,
/// o las quita si el servidor las pone solo.
#[uniffi::export]
pub fn duplicate_row_json(text: &str, columns: &[String], removes: bool) -> Result<String> {
    let mut row = parse_row(text)?;
    for column in columns {
        if removes {
            row.shift_remove(column);
        } else if let Some(value) = row.get_mut(column) {
            *value = Value::Null;
        }
    }
    Ok(format!("{:#}", Value::Object(row)))
}

/// Una fila por llenar, con sus columnas en orden.
#[uniffi::export]
pub fn blank_row_json(columns: Vec<String>) -> String {
    let fields = columns.into_iter().map(|name| (name, Value::Null));
    format!("{:#}", Value::Object(fields.collect()))
}

fn parse(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|error| {
        let (line, column) = (error.line(), error.column());
        invalid(format!(
            "JSON inválido en la línea {line}, columna {column}"
        ))
    })
}

fn parse_row(text: &str) -> Result<Map<String, Value>> {
    match parse(text)? {
        Value::Object(row) => Ok(row),
        _ => Err(invalid("la fila debe ser un objeto JSON".into())),
    }
}

/// En una columna JSON, un texto conserva sus comillas.
fn column_text(value: Value, is_json: bool, dialect: SqlDialect) -> Option<String> {
    match value {
        Value::Null => None,
        value if is_json => Some(value.to_string()),
        Value::String(text) => Some(text),
        // MySQL no tiene booleanos: son 1 y 0.
        Value::Bool(value) if dialect == SqlDialect::MySql => Some(u8::from(value).to_string()),
        value => Some(value.to_string()),
    }
}

fn invalid(detail: String) -> ConnectionError {
    ConnectionError::InvalidQuery { detail }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(edited: &str) -> Result<Vec<(String, Option<String>)>> {
        let original = r#"{"id": 1, "nota": "a", "datos": {"b": 1}, "activo": 0}"#;
        let json_columns = ["datos".to_owned()];
        let changes = row_json_changes(original, edited, &json_columns, SqlDialect::MySql)?;
        Ok(changes
            .into_iter()
            .map(|cell| (cell.column, cell.value))
            .collect())
    }

    #[test]
    fn finds_only_the_columns_that_changed() {
        let edited = r#"{"id": 1, "nota": null, "datos": "x", "activo": true}"#;
        assert_eq!(
            changes(edited).unwrap(),
            [
                ("nota".into(), None),
                ("datos".into(), Some(r#""x""#.into())),
                ("activo".into(), Some("1".into())),
            ]
        );
    }

    #[test]
    fn duplicates_without_the_identifier() {
        let row = r#"{"id": 1, "a": 2}"#;
        let blank = blank_row_json(vec!["id".into(), "a".into()]);
        let copy = duplicate_row_json(row, &["id".into()], false).unwrap();
        let changes = row_json_changes(&blank, &copy, &[], SqlDialect::MySql).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(
            duplicate_row_json(row, &["id".into()], true).unwrap(),
            "{\n  \"a\": 2\n}"
        );
    }

    #[test]
    fn rejects_other_columns_and_says_where_json_breaks() {
        assert!(changes(r#"{"id": 1}"#).is_err());
        assert!(changes(r#"{"id": 1, "nota": "a", "datos": 1, "activo": 0, "z": 1}"#).is_err());
        assert_eq!(
            validate_json("{\n  \"a\": ,\n}"),
            Err(invalid("JSON inválido en la línea 2, columna 8".into()))
        );
        assert_eq!(format_json("[1]").unwrap(), "[\n  1\n]");
    }
}
