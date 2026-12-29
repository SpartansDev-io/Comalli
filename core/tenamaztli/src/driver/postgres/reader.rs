use std::path::PathBuf;
use std::pin::pin;

use futures_util::TryStreamExt;
use tokio_postgres::types::Type;
use tokio_postgres::{
    Client, Column, SimpleQueryMessage, SimpleQueryRow, Statement as PreparedStatement,
};

use crate::csv::CsvFile;
use crate::driver::cell::text_cell;
use crate::driver::{EXPORT_LIMIT, PAGE_SIZE, next_offset};
use crate::error::{ConnectionError, Result};
use crate::query::{ExportSummary, QueryPage};
use crate::sql::{EditableColumn, EditableTable, Statement, StatementKind};

/// Prepararla da las columnas y hace que el servidor rechace varias sentencias
/// juntas. Los valores llegan después ya escritos como texto por el servidor.
async fn prepare(client: &Client, sql: &str) -> Result<PreparedStatement> {
    let prepared = client.prepare(sql).await?;
    if prepared.params().is_empty() {
        Ok(prepared)
    } else {
        Err(ConnectionError::InvalidQuery {
            detail: "los parámetros como $1 no se admiten: escribe el valor".into(),
        })
    }
}

pub async fn read_page(
    client: &Client,
    statement: &Statement<'_>,
    offset: usize,
) -> Result<QueryPage> {
    let sql = statement.page_sql(offset, PAGE_SIZE + 1);
    let prepared = prepare(client, &sql).await?;
    let columns = prepared.columns();
    let mut to_skip = statement.rows_to_skip(offset);
    let mut fetched = 0;
    let mut rows = Vec::new();
    let mut affected_rows = 0;
    let mut messages = pin!(client.simple_query_raw(&sql).await?);
    while let Some(message) = messages.try_next().await? {
        match message {
            SimpleQueryMessage::Row(_) if to_skip > 0 => to_skip -= 1,
            SimpleQueryMessage::Row(row) => {
                fetched += 1;
                if rows.len() < PAGE_SIZE {
                    rows.push(row_cells(&row));
                }
            }
            SimpleQueryMessage::CommandComplete(count) => affected_rows = count,
            _ => {}
        }
    }
    let editable = if statement.reads_one_table {
        editable_table(client, columns).await?
    } else {
        None
    };
    Ok(QueryPage {
        columns: column_names(columns),
        rows,
        next_cursor: next_offset(offset, fetched),
        affected_rows: (statement.kind == StatementKind::Write).then_some(affected_rows),
        started_transaction: false,
        editable,
        row_ids: Vec::new(),
        ..Default::default()
    })
}

pub async fn read_row(
    client: &Client,
    statement: &Statement<'_>,
    offset: usize,
    expected: &[Option<String>],
) -> Result<String> {
    let sql = statement.page_sql(offset, 1);
    let prepared = prepare(client, &sql).await?;
    let columns = prepared.columns();
    let mut to_skip = statement.rows_to_skip(offset);
    let mut messages = pin!(client.simple_query_raw(&sql).await?);
    while let Some(message) = messages.try_next().await? {
        let SimpleQueryMessage::Row(row) = message else {
            continue;
        };
        if to_skip > 0 {
            to_skip -= 1;
        } else if row_cells(&row) == expected {
            return Ok(format!("{:#}", row_json(columns, &row)));
        } else {
            break;
        }
    }
    Err(ConnectionError::RowChanged)
}

pub async fn export_rows(
    client: &Client,
    statement: &Statement<'_>,
    path: PathBuf,
) -> Result<ExportSummary> {
    let sql = statement.page_sql(0, EXPORT_LIMIT + 1);
    let prepared = prepare(client, &sql).await?;
    let columns = prepared.columns();
    let mut csv = CsvFile::create(path, &column_names(columns)).await?;
    let mut rows = 0;
    let mut messages = pin!(client.simple_query_raw(&sql).await?);
    while let Some(message) = messages.try_next().await? {
        let SimpleQueryMessage::Row(row) = message else {
            continue;
        };
        rows += 1;
        if rows <= EXPORT_LIMIT {
            csv.write_row((0..row.len()).map(|index| row.get(index)))
                .await?;
        }
    }
    csv.finish().await?;
    Ok(ExportSummary {
        rows: rows.min(EXPORT_LIMIT) as u64,
        is_truncated: rows > EXPORT_LIMIT,
    })
}

fn row_cells(row: &SimpleQueryRow) -> Vec<Option<String>> {
    (0..row.len())
        .map(|index| row.get(index).map(|text| text_cell(text.to_owned())))
        .collect()
}

fn column_names(columns: &[Column]) -> Vec<String> {
    columns
        .iter()
        .map(|column| column.name().to_owned())
        .collect()
}

fn row_json(columns: &[Column], row: &SimpleQueryRow) -> serde_json::Value {
    let fields = columns.iter().enumerate().map(|(index, column)| {
        let value = row
            .get(index)
            .map_or(serde_json::Value::Null, |text| json_value(column, text));
        (column.name().to_owned(), value)
    });
    serde_json::Value::Object(fields.collect())
}

/// Un `NUMERIC` se queda como texto: convertirlo perdería precisión.
fn json_value(column: &Column, text: &str) -> serde_json::Value {
    let parsed = match *column.type_() {
        Type::INT2 | Type::INT4 | Type::INT8 | Type::OID | Type::FLOAT4 | Type::FLOAT8 => {
            serde_json::from_str(text).ok()
        }
        Type::JSON | Type::JSONB => serde_json::from_str(text).ok(),
        Type::BOOL => Some((text == "t").into()),
        _ => None,
    };
    parsed.unwrap_or_else(|| text.into())
}

/// El resultado solo trae números de tabla y de columna; los nombres y la clave
/// primaria están en el catálogo.
async fn editable_table(client: &Client, columns: &[Column]) -> Result<Option<EditableTable>> {
    let Some(table) = columns.first().and_then(Column::table_oid) else {
        return Ok(None);
    };
    let positions: Option<Vec<i16>> = columns
        .iter()
        .map(|column| {
            column
                .column_id()
                .filter(|_| column.table_oid() == Some(table))
        })
        .collect();
    let Some(positions) = positions else {
        return Ok(None);
    };
    let query = "SELECT current_database()::text, n.nspname::text, c.relname::text, \
            a.attnum, a.attname::text, a.attnum = ANY (coalesce(i.indkey::int2[], '{}')) \
         FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 \
         LEFT JOIN pg_index i ON i.indrelid = c.oid AND i.indisprimary \
         WHERE c.oid = $1 AND c.relkind IN ('r', 'p')";
    let attributes = client.query_typed(query, &[(&table, Type::OID)]).await?;
    let Some(first) = attributes.first() else {
        return Ok(None);
    };
    let mut editable = EditableTable {
        database: first.try_get(0)?,
        schema: first.try_get(1)?,
        name: first.try_get(2)?,
        columns: Vec::with_capacity(columns.len()),
    };
    for (column, position) in columns.iter().zip(positions) {
        let attribute = attributes
            .iter()
            .find(|attribute| attribute.try_get::<_, i16>(3).ok() == Some(position));
        let Some(attribute) = attribute else {
            return Ok(None);
        };
        editable.columns.push(EditableColumn {
            name: attribute.try_get(4)?,
            is_primary_key: attribute.try_get(5)?,
            is_binary: *column.type_() == Type::BYTEA,
            is_json: [Type::JSON, Type::JSONB].contains(column.type_()),
        });
    }
    Ok(Some(editable))
}
