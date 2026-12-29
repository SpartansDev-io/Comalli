//! Edición de documentos de `MongoDB` y keys de Redis contra los servidores de
//! `docker-compose.yml`. Se ejecuta con `make test-integration`.

use std::sync::Arc;

use mongodb::bson::{Bson, Document, doc};
use tenamaztli::{
    CellChange, CellFilter, ColumnSort, ConnectionConfig, ConnectionError, ConnectionManager,
    ConnectionObserver, DeleteRequest, DocumentChange, DocumentFormat, Engine, FilterOperator,
    InsertRequest, QueryPage, QueryRequest, Refinement, RowChange, RowDocument, RowRequest,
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

    async fn refined(
        &self,
        text: &str,
        (column, operator, value): (&str, FilterOperator, Option<&str>),
        sort: Option<&str>,
    ) -> Result<QueryPage, ConnectionError> {
        let request = QueryRequest {
            id: text.into(),
            text: text.into(),
            target: self.target.clone(),
            refinement: Refinement {
                filters: vec![CellFilter {
                    column: column.into(),
                    operator,
                    value: value.map(str::to_owned),
                }],
                sort: sort.map(|column| ColumnSort {
                    column: column.into(),
                    is_descending: true,
                }),
            },
            ..Default::default()
        };
        self.manager.query(ID.into(), request).await
    }

    async fn insert(&self, text: &str) -> Result<(), ConnectionError> {
        let request = InsertRequest {
            id: "crear".into(),
            target: self.target.clone(),
            text: text.into(),
        };
        self.manager.insert(ID.into(), request).await
    }

    async fn delete(&self, row_ids: Vec<String>) -> Result<(), ConnectionError> {
        let request = DeleteRequest {
            id: "borrar".into(),
            target: self.target.clone(),
            row_ids,
        };
        self.manager.delete(ID.into(), request).await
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
        let deleted = session.delete(page.row_ids).await;
        assert_eq!(deleted, Err(ConnectionError::ReadOnly));
        let inserted = session.insert("{}").await;
        assert_eq!(inserted, Err(ConnectionError::ReadOnly));
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_creates_filters_sorts_and_deletes_documents() {
    mongo_collection("crud").await.unwrap();
    let session = Session::mongo("crud", false).await.unwrap();
    session
        .insert(r#"{"nombre": "Beto (2)", "folio": 9}"#)
        .await
        .unwrap();
    session
        .insert(r#"{"nombre": "Caro", "folio": "9"}"#)
        .await
        .unwrap();

    for (filter, names) in [
        (
            ("folio", FilterOperator::Equals, Some("9")),
            "Caro,Beto (2)",
        ),
        (("folio", FilterOperator::Differs, Some("9")), "Ana"),
        (("folio", FilterOperator::AtMost, Some("8")), "Ana"),
        (
            ("nombre", FilterOperator::Contains, Some("beto (")),
            "Beto (2)",
        ),
        (("alta", FilterOperator::Equals, None), "Caro,Beto (2)"),
        (
            (
                "alta",
                FilterOperator::Equals,
                Some("2023-11-14T22:13:20.123Z"),
            ),
            "Ana",
        ),
    ] {
        let page = session.refined("{}", filter, Some("nombre")).await.unwrap();
        let index = page.columns.iter().position(|name| name == "nombre");
        let found: Vec<String> = page
            .rows
            .iter()
            .filter_map(|row| row[index.unwrap()].clone())
            .collect();
        assert_eq!(found.join(","), names, "{filter:?}");
    }

    let doomed = session
        .refined("{}", ("folio", FilterOperator::Equals, Some("9")), None)
        .await
        .unwrap();
    session.delete(doomed.row_ids).await.unwrap();
    assert_eq!(session.run("").await.unwrap().rows.len(), 1);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_hides_the_collection_nobody_can_read() {
    let session = Session::mongo("celdas", false).await.unwrap();
    let targets = session.manager.list_targets(ID.into()).await.unwrap();
    assert!(targets.contains(&"admin.system.users".into()));
    assert!(!targets.contains(&"config.system.sessions".into()));

    let request = QueryRequest {
        id: "x".into(),
        target: Some("config.system.sessions".into()),
        ..Default::default()
    };
    let refused = session.manager.query(ID.into(), request).await;
    assert!(
        matches!(&refused, Err(ConnectionError::Server { detail }) if detail.contains("permiso")),
        "{refused:?}"
    );
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn redis_creates_groups_filters_and_deletes_keys() {
    let _: i64 = redis_run("DEL nueva:s nueva:h nueva:l nueva:j")
        .await
        .unwrap();
    let session = Session::redis(false).await.unwrap();
    for text in [
        r#"{"key": "nueva:s", "tipo": "string", "valor": "hola", "ttl": "2 h"}"#,
        r#"{"key": "nueva:h", "tipo": "hash", "valor": {"a": "1"}, "ttl": ""}"#,
        r#"{"key": "nueva:l", "tipo": "list", "valor": ["a", "b"], "ttl": null}"#,
        r#"{"key": "nueva:j", "tipo": "json", "valor": {"a": 1}}"#,
    ] {
        session.insert(text).await.unwrap();
        assert!(session.insert(text).await.is_err(), "{text}");
    }

    let expiration: i64 = redis_run("TTL nueva:s").await.unwrap();
    assert!(expiration > 7_000);
    let namespaces = session.manager.list_targets(ID.into()).await.unwrap();
    assert!(namespaces.contains(&"nueva:*".into()));
    let hashes = session
        .refined(
            "nueva:*",
            ("Tipo", FilterOperator::Equals, Some("hash")),
            None,
        )
        .await
        .unwrap();
    assert_eq!(hashes.rows.len(), 1);
    let unsupported = session
        .refined(
            "nueva:*",
            ("Valor", FilterOperator::Equals, Some("a")),
            None,
        )
        .await;
    assert!(unsupported.is_err());

    let page = session.run("nueva:*").await.unwrap();
    assert_eq!(page.rows.len(), 4);
    session.delete(page.row_ids).await.unwrap();
    assert!(session.run("nueva:*").await.unwrap().rows.is_empty());
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn sql_filters_sorts_and_follows_references() {
    for (engine, port, username) in [
        (Engine::MySql, 33306, "root"),
        (Engine::Postgres, 35432, "postgres"),
    ] {
        let session = Session::open(engine, port, Some(username), Some("comalli".into()), false)
            .await
            .unwrap();
        for sql in [
            "DROP TABLE IF EXISTS filtro_pedidos",
            "DROP TABLE IF EXISTS filtro_clientes",
            "CREATE TABLE filtro_clientes (id INT PRIMARY KEY, nombre VARCHAR(20))",
            "CREATE TABLE filtro_pedidos (id INT PRIMARY KEY, cliente_id INT,
                FOREIGN KEY (cliente_id) REFERENCES filtro_clientes (id))",
            "INSERT INTO filtro_clientes VALUES (1, 'Ana'), (2, 'Beto'), (3, NULL)",
        ] {
            session.run(sql).await.unwrap();
        }
        let all = "SELECT * FROM filtro_clientes";
        for (sql, filter, ids) in [
            (all, ("nombre", FilterOperator::Differs, Some("Ana")), "3,2"),
            (all, ("nombre", FilterOperator::Contains, Some("AN")), "1"),
            (all, ("nombre", FilterOperator::Equals, None), "3"),
            (all, ("id", FilterOperator::AtLeast, Some("2")), "3,2"),
            (
                "SELECT id, id + 1 AS suma FROM filtro_clientes LIMIT 2",
                ("suma", FilterOperator::AtMost, Some("9")),
                "2,1",
            ),
        ] {
            let page = session.refined(sql, filter, Some("id")).await.unwrap();
            let found: Vec<String> = page.rows.iter().filter_map(|row| row[0].clone()).collect();
            assert_eq!(found.join(","), ids, "{engine:?} {filter:?}");
            assert_eq!(page.editable.is_some(), sql == all, "{engine:?} {sql}");
        }

        let tables = session.manager.describe(ID.into(), Some("comalli".into()));
        let tables = tables.await.unwrap();
        let orders = tables.iter().find(|table| table.name == "filtro_pedidos");
        let reference = orders.unwrap().columns[1].reference.clone().unwrap();
        assert_eq!(
            (reference.table.as_str(), reference.column.as_str()),
            ("filtro_clientes", "id")
        );
        assert!(orders.unwrap().columns[0].reference.is_none());
    }
}
