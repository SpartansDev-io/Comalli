//! El contenido completo de una key como texto que se puede editar.

use redis::aio::MultiplexedConnection;
use redis::{FromRedisValue, Pipeline, Value as Reply, cmd, pipe};
use serde_json::{Map, Value, json};

use super::Key;
use crate::error::{ConnectionError, Result};

/// Una colección mayor se muestra incompleta y no se puede editar.
const MAX_ELEMENTS: usize = 1_000;
const MAX_BYTES: usize = 1_024 * 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Json,
    List,
    Hash,
    Set,
    SortedSet,
    Stream,
}

pub struct KeyDocument {
    kind: Kind,
    value: Value,
    /// Falso si está incompleta o contiene datos binarios.
    is_faithful: bool,
}

impl KeyDocument {
    pub async fn read(connection: &mut MultiplexedConnection, key: &Key) -> Result<Self> {
        let kind = kind_of(connection, key).await?;
        let size: usize = ask(connection, size_command(kind), key, &[]).await?;
        let (value, is_utf8) = match kind {
            Kind::Json if size > MAX_BYTES => {
                return Err(invalid("el documento es demasiado grande para mostrarlo"));
            }
            Kind::Json => read_json(connection, key).await?,
            Kind::Text => read_text(connection, key).await?,
            Kind::List | Kind::Set => {
                let command = if kind == Kind::List {
                    "LRANGE"
                } else {
                    "SSCAN"
                };
                read_list(connection, key, command).await?
            }
            Kind::Hash | Kind::SortedSet => read_pairs(connection, key, kind).await?,
            Kind::Stream => read_stream(connection, key).await?,
        };
        let limit = match kind {
            Kind::Text | Kind::Json => MAX_BYTES,
            _ => MAX_ELEMENTS,
        };
        Ok(Self {
            kind,
            value,
            is_faithful: is_utf8 && size <= limit,
        })
    }

    /// La base sobre la que se crea una key nueva.
    pub fn empty(kind: &str) -> Result<Self> {
        let (kind, value) = match kind {
            "string" => (Kind::Text, json!("")),
            "json" => (Kind::Json, Value::Null),
            "list" => (Kind::List, json!([])),
            "hash" => (Kind::Hash, json!({})),
            "set" => (Kind::Set, json!([])),
            "zset" => (Kind::SortedSet, json!({})),
            _ => {
                return Err(invalid(
                    "el tipo debe ser string, hash, list, set, zset o json",
                ));
            }
        };
        Ok(Self {
            kind,
            value,
            is_faithful: true,
        })
    }

    pub fn is_json(&self) -> bool {
        self.kind != Kind::Text
    }

    pub fn is_editable(&self) -> bool {
        self.is_faithful && self.kind != Kind::Stream
    }

    pub fn text(&self) -> String {
        match &self.value {
            Value::String(text) if self.kind == Kind::Text => text.clone(),
            value => format!("{value:#}"),
        }
    }

    /// Las órdenes que llevan del contenido actual al editado. Cambian solo lo
    /// distinto, y añaden antes de quitar para que la key no llegue a vaciarse:
    /// perdería su caducidad.
    pub fn changes(&self, key: &Key, original: &str, edited: &str) -> Result<Pipeline> {
        if !self.is_editable() {
            return Err(invalid("este contenido no se puede editar aquí"));
        }
        if self.parse(original)? != self.value {
            return Err(ConnectionError::RowChanged);
        }
        let edited = self.parse(edited)?;
        let mut pipeline = pipe();
        pipeline.atomic();
        match (&self.value, &edited) {
            (_, Value::String(text)) if self.kind == Kind::Text => {
                pipeline.cmd("SET").arg(key).arg(text).arg("KEEPTTL");
            }
            (_, value) if self.kind == Kind::Json => {
                let json = value.to_string();
                pipeline.cmd("JSON.SET").arg(key).arg("$").arg(json);
            }
            (Value::Array(old), Value::Array(new)) if self.kind == Kind::List => {
                change_list(&mut pipeline, key, &texts(old)?, &texts(new)?)?;
            }
            (Value::Array(old), Value::Array(new)) => {
                change_set(&mut pipeline, key, &texts(old)?, &texts(new)?)?;
            }
            (Value::Object(old), Value::Object(new)) => {
                self.change_pairs(&mut pipeline, key, old, new)?;
            }
            (Value::Array(_), _) => return Err(invalid("debe ser una lista JSON")),
            _ => return Err(invalid("debe ser un objeto JSON")),
        }
        Ok(pipeline)
    }

    fn parse(&self, text: &str) -> Result<Value> {
        if self.kind == Kind::Text {
            Ok(text.into())
        } else {
            serde_json::from_str(text).map_err(|error| invalid(&error.to_string()))
        }
    }

    fn change_pairs(
        &self,
        pipeline: &mut Pipeline,
        key: &Key,
        old: &Map<String, Value>,
        new: &Map<String, Value>,
    ) -> Result<()> {
        reject_empty(new.is_empty())?;
        for (name, value) in new
            .iter()
            .filter(|(name, value)| old.get(*name) != Some(value))
        {
            if self.kind == Kind::Hash {
                pipeline.cmd("HSET").arg(key).arg(name).arg(text(value)?);
            } else {
                pipeline.cmd("ZADD").arg(key).arg(score(value)?).arg(name);
            }
        }
        let remove = if self.kind == Kind::Hash {
            "HDEL"
        } else {
            "ZREM"
        };
        for name in old.keys().filter(|name| !new.contains_key(*name)) {
            pipeline.cmd(remove).arg(key).arg(name);
        }
        Ok(())
    }
}

fn change_list(pipeline: &mut Pipeline, key: &Key, old: &[String], new: &[String]) -> Result<()> {
    reject_empty(new.is_empty())?;
    for (index, (previous, value)) in old.iter().zip(new).enumerate() {
        if previous != value {
            pipeline.cmd("LSET").arg(key).arg(index).arg(value);
        }
    }
    for value in new.iter().skip(old.len()) {
        pipeline.cmd("RPUSH").arg(key).arg(value);
    }
    if new.len() < old.len() {
        pipeline.cmd("LTRIM").arg(key).arg(0).arg(new.len() - 1);
    }
    Ok(())
}

fn change_set(pipeline: &mut Pipeline, key: &Key, old: &[String], new: &[String]) -> Result<()> {
    reject_empty(new.is_empty())?;
    for value in new.iter().filter(|value| !old.contains(value)) {
        pipeline.cmd("SADD").arg(key).arg(value);
    }
    for value in old.iter().filter(|value| !new.contains(value)) {
        pipeline.cmd("SREM").arg(key).arg(value);
    }
    Ok(())
}

fn reject_empty(is_empty: bool) -> Result<()> {
    if is_empty {
        Err(invalid("vaciarla borraría la key"))
    } else {
        Ok(())
    }
}

fn texts(values: &[Value]) -> Result<Vec<String>> {
    values.iter().map(text).collect()
}

/// Redis solo guarda textos: un número o un booleano se escribe tal cual.
fn text(value: &Value) -> Result<String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(_) | Value::Bool(_) => Ok(value.to_string()),
        _ => Err(invalid("cada elemento debe ser un texto")),
    }
}

fn score(value: &Value) -> Result<String> {
    let score = text(value)?;
    if score.parse::<f64>().is_ok_and(|score| !score.is_nan()) {
        Ok(score)
    } else {
        Err(invalid("la puntuación debe ser un número"))
    }
}

fn invalid(detail: &str) -> ConnectionError {
    ConnectionError::InvalidQuery {
        detail: detail.into(),
    }
}

async fn kind_of(connection: &mut MultiplexedConnection, key: &Key) -> Result<Kind> {
    let kind: String = ask(connection, "TYPE", key, &[]).await?;
    match kind.as_str() {
        "string" => Ok(Kind::Text),
        "ReJSON-RL" => Ok(Kind::Json),
        "list" => Ok(Kind::List),
        "hash" => Ok(Kind::Hash),
        "set" => Ok(Kind::Set),
        "zset" => Ok(Kind::SortedSet),
        "stream" => Ok(Kind::Stream),
        "none" => Err(ConnectionError::RowChanged),
        other => Err(invalid(&format!("el tipo {other} no se puede mostrar"))),
    }
}

fn size_command(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "STRLEN",
        Kind::Json => "MEMORY USAGE",
        Kind::List => "LLEN",
        Kind::Hash => "HLEN",
        Kind::Set => "SCARD",
        Kind::SortedSet => "ZCARD",
        Kind::Stream => "XLEN",
    }
}

async fn ask<T: FromRedisValue>(
    connection: &mut MultiplexedConnection,
    command: &str,
    key: &Key,
    arguments: &[&str],
) -> Result<T> {
    let mut words = command.split(' ');
    let mut command = cmd(words.next().unwrap_or_default());
    for word in words {
        command.arg(word);
    }
    Ok(command
        .arg(key)
        .arg(arguments)
        .query_async(connection)
        .await?)
}

async fn read_json(connection: &mut MultiplexedConnection, key: &Key) -> Result<(Value, bool)> {
    let text: String = ask(connection, "JSON.GET", key, &[]).await?;
    let value = serde_json::from_str(&text).map_err(|error| invalid(&error.to_string()))?;
    Ok((value, true))
}

async fn read_text(connection: &mut MultiplexedConnection, key: &Key) -> Result<(Value, bool)> {
    let end = (MAX_BYTES - 1).to_string();
    let bytes: Vec<u8> = ask(connection, "GETRANGE", key, &["0", &end]).await?;
    let (text, is_utf8) = decode(bytes);
    Ok((text.into(), is_utf8))
}

async fn read_list(
    connection: &mut MultiplexedConnection,
    key: &Key,
    command: &str,
) -> Result<(Value, bool)> {
    let count = MAX_ELEMENTS.to_string();
    let last = (MAX_ELEMENTS - 1).to_string();
    let items: Vec<Vec<u8>> = if command == "LRANGE" {
        ask(connection, command, key, &["0", &last]).await?
    } else {
        scan_all(connection, command, key, &count).await?
    };
    let (mut items, are_utf8): (Vec<String>, Vec<bool>) = items.into_iter().map(decode).unzip();
    if command != "LRANGE" {
        // Un conjunto no tiene orden: sin esto cambiaría en cada lectura.
        items.sort_unstable();
        items.dedup();
    }
    Ok((items.into(), !are_utf8.contains(&false)))
}

/// Un `SCAN` puede repartir en varias vueltas hasta la colección más pequeña.
async fn scan_all(
    connection: &mut MultiplexedConnection,
    command: &str,
    key: &Key,
    count: &str,
) -> Result<Vec<Vec<u8>>> {
    let mut cursor = String::from("0");
    let mut items = Vec::new();
    loop {
        let (next, batch): (String, Vec<Vec<u8>>) =
            ask(connection, command, key, &[&cursor, "COUNT", count]).await?;
        items.extend(batch);
        // Con pares, cada elemento ocupa dos lugares.
        if next == "0" || items.len() >= MAX_ELEMENTS * 2 {
            return Ok(items);
        }
        cursor = next;
    }
}

async fn read_pairs(
    connection: &mut MultiplexedConnection,
    key: &Key,
    kind: Kind,
) -> Result<(Value, bool)> {
    let count = MAX_ELEMENTS.to_string();
    let command = if kind == Kind::Hash { "HSCAN" } else { "ZSCAN" };
    let items = scan_all(connection, command, key, &count).await?;
    let mut are_utf8 = true;
    let mut pairs: Vec<(String, Value)> = Vec::new();
    for [name, value] in items.as_chunks().0 {
        let (name, is_name_utf8) = decode(name.clone());
        let (value, is_value_utf8) = decode(value.clone());
        are_utf8 = are_utf8 && is_name_utf8 && is_value_utf8;
        let value = match value.parse::<serde_json::Number>() {
            Ok(score) if kind == Kind::SortedSet => score.into(),
            _ => value.into(),
        };
        pairs.push((name, value));
    }
    if kind == Kind::SortedSet {
        let score = |value: &Value| value.as_f64().unwrap_or(f64::INFINITY);
        pairs.sort_by(|a, b| score(&a.1).total_cmp(&score(&b.1)).then(a.0.cmp(&b.0)));
    }
    Ok((Value::Object(pairs.into_iter().collect()), are_utf8))
}

async fn read_stream(connection: &mut MultiplexedConnection, key: &Key) -> Result<(Value, bool)> {
    let count = MAX_ELEMENTS.to_string();
    let entries: Vec<(String, Vec<(Reply, Reply)>)> =
        ask(connection, "XRANGE", key, &["-", "+", "COUNT", &count]).await?;
    let entries = entries.into_iter().map(|(id, fields)| {
        let fields: Map<String, Value> = fields
            .iter()
            .map(|(name, value)| (reply_text(name), reply_text(value).into()))
            .collect();
        json!({ "id": id, "campos": fields })
    });
    Ok((entries.collect(), true))
}

fn reply_text(reply: &Reply) -> String {
    redis::from_redis_value_ref::<Vec<u8>>(reply).map_or_else(|_| String::new(), |b| decode(b).0)
}

/// El segundo valor dice si era texto; si no, lo que se muestra es aproximado.
fn decode(bytes: Vec<u8>) -> (String, bool) {
    match String::from_utf8(bytes) {
        Ok(text) => (text, true),
        Err(error) => (
            String::from_utf8_lossy(error.as_bytes()).into_owned(),
            false,
        ),
    }
}
