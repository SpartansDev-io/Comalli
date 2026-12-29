use redis::aio::MultiplexedConnection;
use serde_json::{Map, Value};

use super::Key;
use super::document::KeyDocument;
use super::edit::{execute, invalid, parse_seconds, reject_existing};
use crate::error::Result;

/// Crea una key a partir de `{"key", "tipo", "valor", "ttl"}`.
pub async fn create_key(connection: &mut MultiplexedConnection, text: &str) -> Result<()> {
    let fields: Map<String, Value> =
        serde_json::from_str(text).map_err(|error| invalid(&error.to_string()))?;
    let field = |name: &str| match fields.get(name) {
        Some(Value::String(text)) => text.clone(),
        None | Some(Value::Null) => String::new(),
        Some(value) => value.to_string(),
    };
    let name = field("key");
    let key: Key = name.clone().into_bytes();
    let empty = KeyDocument::empty(&field("tipo"))?;
    reject_existing(connection, &name).await?;
    let mut pipeline = empty.changes(&key, &empty.text(), &field("valor"))?;
    let expiration = field("ttl");
    if !expiration.trim().is_empty() {
        let seconds = parse_seconds(expiration.trim())?;
        pipeline.cmd("EXPIRE").arg(&key).arg(seconds);
    }
    execute(connection, &pipeline).await
}
