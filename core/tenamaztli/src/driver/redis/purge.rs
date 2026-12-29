//! Borrado de muchas keys a la vez. `UNLINK` y `ASYNC` liberan la memoria aparte,
//! para no detener a los demás clientes del servidor.

use redis::aio::MultiplexedConnection;

use super::edit::invalid;
use super::{FIRST_CURSOR, Key};
use crate::error::Result;

const KEYS_PER_SCAN: usize = 1_000;

pub async fn count_keys(connection: &mut MultiplexedConnection) -> Result<u64> {
    Ok(redis::cmd("DBSIZE").query_async(connection).await?)
}

/// Vacía solo la base de la conexión, nunca las demás del servidor. Cuenta en la
/// misma transacción, para informar exactamente lo que se borró.
pub async fn flush_database(connection: &mut MultiplexedConnection) -> Result<u64> {
    let (deleted, ()): (u64, ()) = redis::pipe()
        .atomic()
        .cmd("DBSIZE")
        .cmd("FLUSHDB")
        .arg("ASYNC")
        .query_async(connection)
        .await?;
    Ok(deleted)
}

/// Recorre la base completa, así que en una muy grande tarda. Soltar el futuro lo
/// detiene, pero no devuelve lo ya borrado.
pub async fn delete_matching(connection: &mut MultiplexedConnection, pattern: &str) -> Result<u64> {
    if pattern.is_empty() {
        return Err(invalid("falta el patrón de las keys que se van a borrar"));
    }
    let mut cursor = String::from(FIRST_CURSOR);
    let mut deleted = 0;
    loop {
        let (next, keys): (String, Vec<Key>) = redis::cmd("SCAN")
            .arg(&cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(KEYS_PER_SCAN)
            .query_async(connection)
            .await?;
        if !keys.is_empty() {
            let batch: u64 = redis::cmd("UNLINK")
                .arg(keys)
                .query_async(connection)
                .await?;
            deleted += batch;
        }
        cursor = next;
        if cursor == FIRST_CURSOR {
            return Ok(deleted);
        }
    }
}
