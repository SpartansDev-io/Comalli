//! Edición de documentos de `MongoDB` y keys de Redis contra los servidores de
//! `docker-compose.yml`. Se ejecuta con `make test-integration`.

use std::sync::Arc;

use mongodb::bson::{Bson, Document, doc};
use tenamaztli::{
    CellChange, ConnectionConfig, ConnectionError, ConnectionManager, ConnectionObserver,
    DocumentChange, DocumentFormat, Engine, QueryPage, QueryRequest, RowChange, RowDocument,
    RowRequest,
};

const ID: &str = "edicion";
const PASSWORD: &str = "comalli-test";

struct SilentObserver;

impl ConnectionObserver for SilentObserver {
    fn connection_closed_by_inactivity(&self, _id: String) {}
}

struct Session {
    manager: ConnectionManager,
    target: Option<String>,
}

impl Session {
    async fn mongo(collection: &str, read_only: bool) -> Result<Self, ConnectionError> {
        let target = format!("edicion.{collection}");
        Self::open(
            Engine::MongoDb,
            37017,
            Some("root"),
            Some(target),
            read_only,
        )
        .await
    }

    async fn redis(read_only: bool) -> Result<Self, ConnectionError> {
        Self::open(Engine::Redis, 36379, None, None, read_only).await
    }

    async fn open(
        engine: Engine,
        port: u16,
        username: Option<&str>,
        target: Option<String>,
        read_only: bool,
    ) -> Result<Self, ConnectionError> {
        let manager = ConnectionManager::new(Arc::new(SilentObserver));
        let config = ConnectionConfig {
            engine,
            host: "127.0.0.1".into(),
            port,
            username: username.map(str::to_owned),
            password: Some(PASSWORD.into()),
            read_only,
            ..Default::default()
        };
        manager.connect(ID.into(), config).await?;
        Ok(Self { manager, target })
    }

    async fn run(&self, text: &str) -> Result<QueryPage, ConnectionError> {
        let request = QueryRequest {
            id: text.into(),
            text: text.into(),
            target: self.target.clone(),
            ..Default::default()
        };
        self.manager.query(ID.into(), request).await
    }

    async fn document(&self, text: &str, page: &QueryPage) -> Result<RowDocument, ConnectionError> {
        let request = RowRequest {
            query: QueryRequest {
                id: "fila".into(),
                text: text.into(),
                target: self.target.clone(),
                ..Default::default()
            },
            index: 0,
            columns: page.columns.clone(),
            cells: page.rows[0].clone(),
            row_id: page.row_ids[0].clone(),
        };
        self.manager.full_row(ID.into(), request).await
    }

    async fn save_cell(
        &self,
        page: &QueryPage,
        column: &str,
        value: Option<&str>,
    ) -> Result<(), ConnectionError> {
        let index = page.columns.iter().position(|name| name == column);
        let change = RowChange {
            id: "celda".into(),
            target: self.target.clone(),
            row_id: page.row_ids[0].clone(),
            cells: vec![CellChange {
                column: column.into(),
                previous: index.and_then(|index| page.rows[0][index].clone()),
                value: value.map(str::to_owned),
            }],
        };
        self.manager.save_cells(ID.into(), change).await
    }

    async fn save_document(
        &self,
        page: &QueryPage,
        original: &str,
        edited: &str,
    ) -> Result<(), ConnectionError> {
        let change = DocumentChange {
            id: "documento".into(),
            target: self.target.clone(),
            row_id: page.row_ids[0].clone(),
            original: original.into(),
            edited: edited.into(),
        };
        self.manager.save_document(ID.into(), change).await
    }
}

async fn mongo_collection(name: &str) -> mongodb::error::Result<mongodb::Collection<Document>> {
    let uri = format!("mongodb://root:{PASSWORD}@127.0.0.1:37017");
    let client = mongodb::Client::with_uri_str(uri).await?;
    let collection = client.database("edicion").collection(name);
    collection.drop().await?;
    let document = doc! {
        "nombre": "Ana",
        "folio": 7_i64,
        "alta": mongodb::bson::DateTime::from_millis(1_700_000_000_123),
        "saldo": 10.0,
        "tags": ["a", "b"],
        "nulo": null,
        "a.b": 1,
    };
    collection.insert_one(document).await?;
    Ok(collection)
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_edits_cells_without_changing_their_type() {
    let collection = mongo_collection("celdas").await.unwrap();
    let session = Session::mongo("celdas", false).await.unwrap();
    let page = session.run("").await.unwrap();

    for (column, value) in [
        ("folio", "8"),
        ("nombre", "99"),
        ("alta", "2026-01-02T03:04:05Z"),
        ("tags", r#"["c"]"#),
        ("nulo", "x"),
    ] {
        let saved = session.save_cell(&page, column, Some(value)).await;
        assert_eq!(saved, Ok(()), "{column}");
    }
    let stale = session.save_cell(&page, "folio", Some("9")).await;
    let identifier = session.save_cell(&page, "_id", Some("9")).await;

    let saved = collection.find_one(doc! {}).await.unwrap().unwrap();
    assert_eq!(saved.get("folio"), Some(&Bson::Int64(8)));
    assert_eq!(saved.get("nombre"), Some(&Bson::String("99".into())));
    assert!(matches!(saved.get("alta"), Some(Bson::DateTime(_))));
    assert_eq!(saved.get_array("tags").unwrap().len(), 1);
    assert_eq!(saved.get_str("nulo").unwrap(), "x");
    assert_eq!(stale, Err(ConnectionError::RowChanged));
    assert!(identifier.is_err());
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_replaces_a_document_only_if_nobody_changed_it() {
    let collection = mongo_collection("documentos").await.unwrap();
    let session = Session::mongo("documentos", false).await.unwrap();
    let page = session.run("").await.unwrap();
    let original = session.document("", &page).await.unwrap().text;

    let edited = original
        .replace("Ana", "Eva")
        .replace("\"nulo\": null,", "");
    let saved = session.save_document(&page, &original, &edited).await;
    let stale = session.save_document(&page, &original, &edited).await;
    let invalid = session.save_document(&page, &edited, "{").await;

    let document = collection.find_one(doc! {}).await.unwrap().unwrap();
    assert_eq!(saved, Ok(()));
    assert_eq!(document.get_str("nombre").unwrap(), "Eva");
    assert_eq!(document.get("folio"), Some(&Bson::Int64(7)));
    assert_eq!(document.get("saldo"), Some(&Bson::Double(10.0)));
    assert!(document.get("nulo").is_none());
    assert_eq!(stale, Err(ConnectionError::RowChanged));
    assert!(invalid.is_err());
}

async fn redis_connection() -> redis::RedisResult<redis::aio::MultiplexedConnection> {
    let uri = format!("redis://:{PASSWORD}@127.0.0.1:36379");
    let client = redis::Client::open(uri)?;
    client.get_multiplexed_async_connection().await
}

async fn redis_run<T: redis::FromRedisValue>(command: &str) -> redis::RedisResult<T> {
    let mut words = command.split(' ');
    let mut command = redis::cmd(words.next().unwrap_or_default());
    for word in words {
        command.arg(word);
    }
    let mut connection = redis_connection().await?;
    command.query_async(&mut connection).await
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn redis_edits_the_value_expiration_and_name_of_a_key() {
    let _: i64 = redis_run("DEL celda:1 celda:2").await.unwrap();
    let _: () = redis_run("SET celda:1 hola EX 500").await.unwrap();
    let session = Session::redis(false).await.unwrap();
    let page = session.run("celda:1").await.unwrap();

    let value = session.save_cell(&page, "Valor", Some("adiós")).await;
    let stale = session.save_cell(&page, "Valor", Some("otro")).await;
    let kept: i64 = redis_run("TTL celda:1").await.unwrap();
    let expiration = session.save_cell(&page, "TTL", Some("2 h")).await;
    let extended: i64 = redis_run("TTL celda:1").await.unwrap();
    let persisted = session.save_cell(&page, "TTL", Some("")).await;
    let removed: i64 = redis_run("TTL celda:1").await.unwrap();
    let kind = session.save_cell(&page, "Tipo", Some("list")).await;
    let _: () = redis_run("SET celda:2 x").await.unwrap();
    let taken = session.save_cell(&page, "Key", Some("celda:2")).await;
    let _: i64 = redis_run("DEL celda:2").await.unwrap();
    let renamed = session.save_cell(&page, "Key", Some("celda:2")).await;
    let text: String = redis_run("GET celda:2").await.unwrap();

    assert_eq!(value, Ok(()));
    assert_eq!(stale, Err(ConnectionError::RowChanged));
    assert!((400..=500).contains(&kept), "{kept}");
    assert_eq!(expiration, Ok(()));
    assert!((7_100..=7_200).contains(&extended), "{extended}");
    assert_eq!((persisted, removed), (Ok(()), -1));
    assert!(kind.is_err() && taken.is_err());
    assert_eq!((renamed, text), (Ok(()), "adiós".into()));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn redis_edits_the_elements_of_every_collection() {
    let session = Session::redis(false).await.unwrap();
    for (seed, key, edited, read, expected) in [
        (
            "RPUSH",
            "ed:lista a b c",
            r#"["z", "b"]"#,
            "LRANGE ed:lista 0 -1",
            "z b",
        ),
        (
            "RPUSH",
            "ed:larga a",
            r#"["a", "b", 3]"#,
            "LRANGE ed:larga 0 -1",
            "a b 3",
        ),
        (
            "SADD",
            "ed:set a b",
            r#"["b", "c"]"#,
            "SORT ed:set ALPHA",
            "b c",
        ),
        (
            "HSET",
            "ed:hash a 1 b 2",
            r#"{"b": "3", "c": "4"}"#,
            "HMGET ed:hash b c",
            "3 4",
        ),
        (
            "ZADD",
            "ed:zset 1 a 2 b",
            r#"{"b": 0.5, "c": 1}"#,
            "ZRANGE ed:zset 0 -1",
            "b c",
        ),
        (
            "JSON.SET",
            r#"ed:json $ {"a":1}"#,
            r#"{"a": 2}"#,
            "JSON.MGET ed:json $.a",
            "[2]",
        ),
    ] {
        let name = key.split(' ').next().unwrap();
        let _: i64 = redis_run(&format!("DEL {name}")).await.unwrap();
        let _: redis::Value = redis_run(&format!("{seed} {key}")).await.unwrap();
        let _: i64 = redis_run(&format!("EXPIRE {name} 500")).await.unwrap();
        let page = session.run(name).await.unwrap();
        let document = session.document(name, &page).await.unwrap();

        let saved = session.save_document(&page, &document.text, edited).await;
        let emptied = session.save_document(&page, edited, "[]").await;
        let stale = session.save_document(&page, &document.text, edited).await;

        let elements: Vec<String> = redis_run(read).await.unwrap();
        let expiration: i64 = redis_run(&format!("TTL {name}")).await.unwrap();
        assert_eq!(saved, Ok(()), "{name}");
        assert_eq!(stale, Err(ConnectionError::RowChanged), "{name}");
        assert_eq!(document.format, DocumentFormat::Json);
        if name != "ed:json" {
            assert!(emptied.is_err(), "{name}");
            assert_eq!(elements.join(" "), expected);
        }
        assert!(expiration > 400, "{name}");
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn redis_shows_long_and_binary_values_without_risking_them() {
    let mut connection = redis_connection().await.unwrap();
    let long = "ñ".repeat(300);
    let mut pipeline = redis::pipe();
    pipeline.cmd("SET").arg("largo:1").arg(&long);
    pipeline.cmd("SET").arg("binario:1").arg(&[0xff_u8, 0x00]);
    pipeline.exec_async(&mut connection).await.unwrap();
    let session = Session::redis(false).await.unwrap();

    let page = session.run("largo:1").await.unwrap();
    let preview = page.rows[0][3].clone().unwrap();
    let cut = session.save_cell(&page, "Valor", Some("x")).await;
    let full = session.document("largo:1", &page).await.unwrap();
    let binary_page = session.run("binario:1").await.unwrap();
    let binary = session.document("binario:1", &binary_page).await.unwrap();
    let damaged = session.save_cell(&binary_page, "Valor", Some("x")).await;

    assert!(
        preview.starts_with("ññ") && preview.ends_with('…'),
        "{preview}"
    );
    assert_eq!(cut, Err(ConnectionError::RowChanged));
    assert_eq!((full.text, full.is_editable), (long, true));
    assert_eq!(full.format, DocumentFormat::PlainText);
    assert!(!binary.is_editable);
    assert!(matches!(damaged, Err(ConnectionError::InvalidQuery { .. })));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn read_only_connections_reject_every_change() {
    mongo_collection("lectura").await.unwrap();
    let _: () = redis_run("SET lectura:1 a").await.unwrap();
    let mongo = Session::mongo("lectura", true).await.unwrap();
    let redis = Session::redis(true).await.unwrap();

    for (session, filter, column) in [(mongo, "", "nombre"), (redis, "lectura:1", "Valor")] {
        let page = session.run(filter).await.unwrap();
        let original = session.document(filter, &page).await.unwrap().text;

        let cell = session.save_cell(&page, column, Some("x")).await;
        let document = session.save_document(&page, &original, "{}").await;

        assert_eq!(cell, Err(ConnectionError::ReadOnly));
        assert_eq!(document, Err(ConnectionError::ReadOnly));
    }
}
