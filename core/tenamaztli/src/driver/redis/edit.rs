//! Cambios sobre las celdas de una key: su nombre, su caducidad o su texto.

use redis::aio::MultiplexedConnection;
use redis::{Pipeline, cmd, pipe};

use super::document::KeyDocument;
use super::{COLUMNS, Key, KeyColumn};
use crate::driver::cell::hex_bytes;
use crate::error::{ConnectionError, Result};
use crate::query::{CellChange, DocumentChange, RowChange};

const NO_EXPIRATION_WORDS: [&str; 2] = ["", "sin expiración"];

/// La conexión debe ser exclusiva: `WATCH` afecta a todo lo que pase por ella.
pub async fn save_document(
    connection: &mut MultiplexedConnection,
    change: &DocumentChange,
) -> Result<()> {
    let key = parse_id(&change.row_id)?;
    watch(connection, &key).await?;
    let document = KeyDocument::read(connection, &key).await?;
    let pipeline = document.changes(&key, &change.original, &change.edited)?;
    execute(connection, &pipeline).await
}

pub async fn save_cells(connection: &mut MultiplexedConnection, change: &RowChange) -> Result<()> {
    let key = parse_id(&change.row_id)?;
    watch(connection, &key).await?;
    let exists: bool = cmd("EXISTS").arg(&key).query_async(connection).await?;
    if !exists {
        return Err(ConnectionError::RowChanged);
    }
    let mut pipeline = pipe();
    pipeline.atomic();
    let mut new_name = None;
    for cell in &change.cells {
        match column(cell)? {
            KeyColumn::Name => new_name = cell.value.clone(),
            KeyColumn::Kind => return Err(invalid("el tipo de una key no se puede cambiar")),
            KeyColumn::Expiration => set_expiration(&mut pipeline, &key, cell)?,
            KeyColumn::Value => set_value(connection, &mut pipeline, &key, cell).await?,
        }
    }
    if let Some(name) = new_name {
        rename(connection, &mut pipeline, &key, &name).await?;
    }
    execute(connection, &pipeline).await
}

pub fn row_id(key: &Key) -> String {
    hex_bytes(key)
}

pub fn parse_id(text: &str) -> Result<Key> {
    let digits: Option<Key> = text
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    digits.ok_or_else(|| invalid("la key no es válida"))
}

fn column(cell: &CellChange) -> Result<KeyColumn> {
    let found = COLUMNS.iter().find(|(name, _)| *name == cell.column);
    found
        .map(|(_, column)| *column)
        .ok_or_else(|| invalid("esa columna no se puede editar"))
}

async fn watch(connection: &mut MultiplexedConnection, key: &Key) -> Result<()> {
    Ok(cmd("WATCH").arg(key).exec_async(connection).await?)
}

/// `EXEC` no devuelve nada si la key cambió después del `WATCH`.
pub async fn execute(connection: &mut MultiplexedConnection, pipeline: &Pipeline) -> Result<()> {
    if pipeline.is_empty() {
        return Ok(());
    }
    let replies: Option<Vec<redis::Value>> = pipeline.query_async(connection).await?;
    replies.map(drop).ok_or(ConnectionError::RowChanged)
}

async fn set_value(
    connection: &mut MultiplexedConnection,
    pipeline: &mut Pipeline,
    key: &Key,
    cell: &CellChange,
) -> Result<()> {
    let (Some(previous), Some(value)) = (&cell.previous, &cell.value) else {
        return Err(invalid("un valor de Redis no puede ser NULL"));
    };
    let document = KeyDocument::read(connection, key).await?;
    if document.is_json() {
        return Err(invalid("edita esta key desde su contenido completo"));
    }
    for command in document.changes(key, previous, value)?.cmd_iter() {
        pipeline.add_command(command.clone());
    }
    Ok(())
}

async fn rename(
    connection: &mut MultiplexedConnection,
    pipeline: &mut Pipeline,
    key: &Key,
    name: &str,
) -> Result<()> {
    reject_existing(connection, name).await?;
    pipeline.cmd("RENAME").arg(key).arg(name);
    Ok(())
}

/// Vigila el nombre, por si alguien crea esa key antes de terminar.
pub async fn reject_existing(connection: &mut MultiplexedConnection, name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(invalid("la key necesita un nombre"));
    }
    watch(connection, &name.as_bytes().to_vec()).await?;
    let is_taken: bool = cmd("EXISTS").arg(name).query_async(connection).await?;
    if is_taken {
        Err(invalid(&format!("ya existe la key «{name}»")))
    } else {
        Ok(())
    }
}

fn set_expiration(pipeline: &mut Pipeline, key: &Key, cell: &CellChange) -> Result<()> {
    let text = cell.value.as_deref().unwrap_or_default().trim();
    if NO_EXPIRATION_WORDS.contains(&text) {
        pipeline.cmd("PERSIST").arg(key);
    } else {
        pipeline.cmd("EXPIRE").arg(key).arg(parse_seconds(text)?);
    }
    Ok(())
}

/// Segundos, o una cantidad con unidad: `90`, `90 s`, `15 m`, `2 h` o `7 d`.
pub fn parse_seconds(text: &str) -> Result<i64> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let unit = match text[end..].trim() {
        "" | "s" => Some(1),
        "m" | "min" => Some(60),
        "h" => Some(3_600),
        "d" => Some(86_400),
        _ => None,
    };
    let seconds = unit.and_then(|unit| text[..end].parse::<i64>().ok()?.checked_mul(unit));
    // Con cero o menos, Redis borraría la key.
    seconds.filter(|seconds| *seconds > 0).ok_or_else(|| {
        invalid("escribe la caducidad como 90 s, 15 m, 2 h o 7 d, o déjala vacía para quitarla")
    })
}

pub fn invalid(detail: &str) -> ConnectionError {
    ConnectionError::InvalidQuery {
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_expirations_with_units() {
        for (text, seconds) in [("90", 90), ("90 s", 90), ("15m", 900), ("7 d", 604_800)] {
            assert_eq!(parse_seconds(text), Ok(seconds), "{text}");
        }
        for invalid in ["0", "-5", "mañana", "1 año", "99999999999999999 d"] {
            assert!(parse_seconds(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn binary_keys_survive_their_id() {
        let key = vec![0xff, 0x00, b'a'];
        assert_eq!(parse_id(&row_id(&key)), Ok(key));
        assert!(parse_id("zz").is_err());
    }
}
