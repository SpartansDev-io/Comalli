use serde_json::{Map, Value};

use crate::csv::push_cell;
use crate::sql::{CellValue, EditableTable, SqlDialect, insert_row_sql};

#[derive(Debug, Clone, uniffi::Enum)]
pub enum CopyFormat {
    Json,
    Csv,
    Markdown,
    Insert {
        table: EditableTable,
        dialect: SqlDialect,
    },
}

/// Filas de la tabla como texto para pegar en otro lugar.
#[uniffi::export]
pub fn copy_rows(columns: &[String], rows: &[Vec<Option<String>>], format: CopyFormat) -> String {
    match format {
        CopyFormat::Json => json(columns, rows),
        CopyFormat::Csv => csv(columns, rows),
        CopyFormat::Markdown => markdown(columns, rows),
        CopyFormat::Insert { table, dialect } => rows
            .iter()
            .map(|row| {
                let values = table
                    .columns
                    .iter()
                    .zip(row)
                    .map(|(column, value)| CellValue {
                        column: column.name.clone(),
                        value: value.clone(),
                    });
                insert_row_sql(&table, &values.collect::<Vec<_>>(), dialect) + ";"
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn json(columns: &[String], rows: &[Vec<Option<String>>]) -> String {
    let rows = rows.iter().map(|row| {
        let fields = columns.iter().cloned().zip(row.iter().map(json_value));
        Value::Object(fields.collect::<Map<_, _>>())
    });
    format!("{:#}", rows.collect::<Value>())
}

/// La celda es texto: se toma como número, objeto o lista solo si al volver a
/// escribirlo queda igual, para no estropear un `007`.
fn json_value(cell: &Option<String>) -> Value {
    let Some(text) = cell else { return Value::Null };
    match serde_json::from_str::<Value>(text) {
        Ok(value @ Value::Number(_)) if is_written_as(&value, text) => value,
        Ok(value @ (Value::Object(_) | Value::Array(_))) => value,
        _ => text.clone().into(),
    }
}

fn is_written_as(value: &Value, text: &str) -> bool {
    let written = value.to_string();
    written == text
}

fn csv(columns: &[String], rows: &[Vec<Option<String>>]) -> String {
    let header = columns.iter().map(|name| Some(name.as_str())).collect();
    let rows = rows
        .iter()
        .map(|row| row.iter().map(Option::as_deref).collect());
    let mut text = String::new();
    for row in std::iter::once::<Vec<Option<&str>>>(header).chain(rows) {
        for (index, cell) in row.into_iter().enumerate() {
            if index > 0 {
                text.push(',');
            }
            push_cell(&mut text, cell);
        }
        text.push('\n');
    }
    text
}

fn markdown(columns: &[String], rows: &[Vec<Option<String>>]) -> String {
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let escape = |text: &str| {
        text.replace('\\', "\\\\")
            .replace('|', "\\|")
            .replace(['\n', '\r'], " ")
    };
    let mut text = line(columns.iter().map(|name| escape(name)).collect());
    text.push_str(&line(vec!["---".into(); columns.len()]));
    for row in rows {
        let cells = row
            .iter()
            .map(|cell| escape(cell.as_deref().unwrap_or("NULL")));
        text.push_str(&line(cells.collect()));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copied(format: CopyFormat) -> String {
        let rows = [
            vec![Some("7".into()), Some("a|b,\"c\"".into())],
            vec![Some("007".into()), None],
        ];
        copy_rows(&["id".into(), "nota".into()], &rows, format)
    }

    #[test]
    fn copies_in_every_format() {
        let json: Value = serde_json::from_str(&copied(CopyFormat::Json)).unwrap();
        assert_eq!(json[0]["id"], serde_json::json!(7));
        assert_eq!(json[1], serde_json::json!({"id": "007", "nota": null}));
        assert_eq!(
            copied(CopyFormat::Csv),
            "id,nota\n7,\"a|b,\"\"c\"\"\"\n007,\n"
        );
        assert!(copied(CopyFormat::Markdown).ends_with("| 007 | NULL |\n"));
        assert!(copied(CopyFormat::Markdown).contains("a\\|b"));
    }
}
