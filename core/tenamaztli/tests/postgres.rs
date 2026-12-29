//! Consultas contra el `PostgreSQL` de `docker-compose.yml`. Se ejecutan con
//! `make test-integration`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tenamaztli::{
    CellValue, ConnectionConfig, ConnectionError, ConnectionManager, ConnectionObserver, Engine,
    QueryPage, QueryRequest, RowEdit, RowRequest, SqlDialect, TransactionMode, update_row_sql,
};

const ID: &str = "postgres";

struct SilentObserver;

impl ConnectionObserver for SilentObserver {
    fn connection_closed_by_inactivity(&self, _id: String) {}
}

struct Server(ConnectionManager);

impl Server {
    async fn open(read_only: bool) -> Result<Self, ConnectionError> {
        let manager = ConnectionManager::new(Arc::new(SilentObserver));
        let config = ConnectionConfig {
            engine: Engine::Postgres,
            host: "127.0.0.1".into(),
            port: 35432,
            username: Some("postgres".into()),
            password: Some("comalli-test".into()),
            read_only,
            ..Default::default()
        };
        manager.connect(ID.into(), config).await?;
        Ok(Self(manager))
    }

    async fn send(&self, request: QueryRequest) -> Result<QueryPage, ConnectionError> {
        self.0.query(ID.into(), request).await
    }

    async fn run(&self, text: &str) -> Result<QueryPage, ConnectionError> {
        self.send(request(text)).await
    }

    async fn run_all(&self, statements: &[&str]) -> Result<(), ConnectionError> {
        for statement in statements {
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn count(&self, table: &str) -> Option<usize> {
        let page = self.run(&format!("SELECT * FROM {table}")).await;
        page.ok().map(|page| page.rows.len())
    }

    async fn is_in_transaction(&self) -> bool {
        self.0.has_open_transaction(ID.into()).await
    }

    async fn end_transaction(&self, commit: bool) -> Result<(), ConnectionError> {
        self.0.end_transaction(ID.into(), commit).await
    }
}

fn request(text: &str) -> QueryRequest {
    QueryRequest {
        id: text.into(),
        text: text.into(),
        target: Some("comalli".into()),
        ..Default::default()
    }
}

fn within(text: &str, transaction: TransactionMode) -> QueryRequest {
    QueryRequest {
        transaction,
        ..request(text)
    }
}

fn text(value: &str) -> Option<String> {
    Some(value.into())
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn pages_and_respects_the_limit_of_the_query() {
    let server = Server::open(false).await.unwrap();
    let numbers = "SELECT n, n FROM generate_series(1, 450) AS n ORDER BY n DESC; -- fin";

    let first = server.run(numbers).await.unwrap();
    let last = QueryRequest {
        cursor: Some("400".into()),
        ..request(numbers)
    };
    let last = server.send(last).await.unwrap();
    let limited = server.run("SELECT 1 FROM pg_class LIMIT 3").await.unwrap();
    let settings = server.run("SHOW ALL").await.unwrap();
    let after_with = server.run("WITH a AS (SELECT 1 AS x) TABLE a").await;

    assert_eq!(first.columns, ["n", "n"]);
    assert_eq!((first.rows.len(), first.next_cursor), (200, text("200")));
    assert_eq!((last.rows.len(), last.next_cursor), (50, None));
    assert_eq!(last.rows[49], [text("1"), text("1")]);
    assert_eq!((limited.rows.len(), limited.next_cursor), (3, None));
    assert_eq!((settings.rows.len(), settings.columns.len()), (200, 3));
    assert_eq!(after_with.unwrap().rows, [[text("1")]]);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn shows_values_as_the_server_writes_them() {
    let server = Server::open(false).await.unwrap();
    let page = server
        .run(
            "SELECT 1.50::numeric, true, '2026-12-28 10:00'::timestamp, ARRAY[1,2], \
                 '{\"a\": 1}'::jsonb, '\\x00ff'::bytea, NULL, 'ñ'",
        )
        .await
        .unwrap();
    let expected = [
        text("1.50"),
        text("t"),
        text("2026-12-28 10:00:00"),
        text("{1,2}"),
        text(r#"{"a": 1}"#),
        text(r"\x00ff"),
        None,
        text("ñ"),
    ];
    assert_eq!(page.rows, [expected]);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn read_only_connection_cannot_be_tricked_into_writing() {
    let writer = Server::open(false).await.unwrap();
    writer
        .run_all(&[
            "DROP TABLE IF EXISTS protegida",
            "CREATE TABLE protegida (id INT)",
            "INSERT INTO protegida VALUES (1)",
            "CREATE OR REPLACE FUNCTION borra() RETURNS INT LANGUAGE sql \
             AS $$ DELETE FROM protegida; SELECT 1 $$",
        ])
        .await
        .unwrap();
    let reader = Server::open(true).await.unwrap();

    for direct in [
        "DELETE FROM protegida",
        "SET default_transaction_read_only = off",
        "COMMIT",
        "WITH x AS (DELETE FROM protegida RETURNING *) SELECT * FROM x",
        "EXPLAIN ANALYZE DELETE FROM protegida",
        "SELECT * INTO copia FROM protegida",
    ] {
        let outcome = reader.run(direct).await;
        assert_eq!(outcome, Err(ConnectionError::ReadOnly), "{direct}");
    }
    reader
        .run("SELECT set_config('default_transaction_read_only', 'off', false)")
        .await
        .unwrap();
    for disguised in [
        "SELECT 1; DELETE FROM protegida",
        "SELECT 1) AS a; COMMIT; DELETE FROM protegida; SELECT * FROM (SELECT 1",
        "SHOW ALL; COMMIT; DELETE FROM protegida",
        "SELECT borra()",
        "SELECT set_config('transaction_read_only', 'off', true), borra()",
    ] {
        let outcome = reader.run(disguised).await;
        assert!(
            matches!(outcome, Err(ConnectionError::Server { .. })),
            "{disguised}: {outcome:?}"
        );
    }
    assert_eq!(writer.count("protegida").await, Some(1));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn writes_report_rows_and_leave_the_session_clean() {
    let server = Server::open(false).await.unwrap();
    server
        .run_all(&[
            "DROP TABLE IF EXISTS escrita",
            "CREATE TABLE escrita (id INT)",
        ])
        .await
        .unwrap();

    let inserted = server.run("INSERT INTO escrita VALUES (1), (2)").await;
    let returned = server
        .run("UPDATE escrita SET id = 3 WHERE id = 2 RETURNING id")
        .await
        .unwrap();
    server.run("SET search_path = pg_catalog").await.unwrap();

    assert_eq!(inserted.unwrap().affected_rows, Some(2));
    assert_eq!(returned.affected_rows, Some(1));
    assert_eq!(returned.rows, [[text("3")]]);
    assert_eq!(server.count("escrita").await, Some(2));
    assert!(!server.is_in_transaction().await);
    server.run("VACUUM escrita").await.unwrap();
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn transactions_survive_errors_and_hold_every_query() {
    let server = Server::open(false).await.unwrap();
    server
        .run_all(&[
            "DROP TABLE IF EXISTS saldos",
            "CREATE TABLE saldos (id INT PRIMARY KEY)",
            "INSERT INTO saldos VALUES (1), (2)",
            "BEGIN",
            "DELETE FROM saldos WHERE id = 1",
        ])
        .await
        .unwrap();

    assert!(server.run("SELECT nada FROM saldos").await.is_err());
    assert!(server.is_in_transaction().await);
    assert_eq!(server.count("saldos").await, Some(1));
    let elsewhere = QueryRequest {
        target: Some("postgres".into()),
        ..request("SELECT 1")
    };
    let refused = server.send(elsewhere).await;
    assert!(matches!(refused, Err(ConnectionError::InvalidQuery { .. })));
    server.end_transaction(false).await.unwrap();
    assert_eq!(server.count("saldos").await, Some(2));
    assert_eq!(
        server.end_transaction(true).await,
        Err(ConnectionError::TransactionLost)
    );

    server
        .run_all(&["BEGIN", "DELETE FROM saldos WHERE id = 1", "COMMIT"])
        .await
        .unwrap();
    assert!(!server.is_in_transaction().await);
    assert_eq!(server.count("saldos").await, Some(1));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn never_writes_outside_the_expected_transaction() {
    let server = Server::open(false).await.unwrap();
    server
        .run_all(&[
            "DROP TABLE IF EXISTS esperada",
            "CREATE TABLE esperada (id INT PRIMARY KEY)",
            "INSERT INTO esperada VALUES (1), (2)",
        ])
        .await
        .unwrap();
    let delete = "DELETE FROM esperada WHERE id = 1";

    let lost = server.send(within(delete, TransactionMode::Required)).await;
    assert_eq!(lost, Err(ConnectionError::TransactionLost));
    for harmless in ["DELETE FROM esperada WHERE id = 9", "DELETE FROM no_existe"] {
        let outcome = server.send(within(harmless, TransactionMode::Ensure)).await;
        assert!(outcome.map_or(true, |page| !page.started_transaction));
        assert!(!server.is_in_transaction().await);
    }

    let other = "DELETE FROM esperada WHERE id = 2";
    let (first, second) = tokio::join!(
        server.send(within(delete, TransactionMode::Ensure)),
        server.send(within(other, TransactionMode::Ensure))
    );
    let started = [first.unwrap(), second.unwrap()].map(|page| page.started_transaction);
    assert_eq!(started.iter().filter(|started| **started).count(), 1);
    server.end_transaction(false).await.unwrap();
    assert_eq!(server.count("esperada").await, Some(2));

    let hidden = "WITH x AS (DELETE FROM esperada RETURNING *) SELECT * FROM x WHERE id = 9";
    let page = server.send(within(hidden, TransactionMode::Ensure)).await;
    assert!(page.unwrap().started_transaction);
    server.end_transaction(false).await.unwrap();
    assert_eq!(server.count("esperada").await, Some(2));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn cancelling_stops_the_server_and_undoes_the_transaction() {
    let server = Server::open(false).await.unwrap();
    server
        .run_all(&[
            "DROP TABLE IF EXISTS cancelada",
            "CREATE TABLE cancelada (id INT)",
            "BEGIN",
            "INSERT INTO cancelada VALUES (1)",
        ])
        .await
        .unwrap();
    let slow = "SELECT pg_sleep(15)";
    let start = Instant::now();

    let (outcome, ()) = tokio::join!(server.run(slow), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        server.0.cancel_query(slow.into());
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let running = "SELECT 1 FROM pg_stat_activity WHERE state = 'active' \
         AND query LIKE '%pg_sleep(15)%' AND pid <> pg_backend_pid()";

    assert_eq!(outcome, Err(ConnectionError::Cancelled));
    assert!(server.run(running).await.unwrap().rows.is_empty());
    assert!(!server.is_in_transaction().await);
    assert_eq!(server.count("cancelada").await, Some(0));
    assert!(start.elapsed().as_secs() < 5);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn describes_schemas_and_edits_cells() {
    let server = Server::open(false).await.unwrap();
    server
        .run_all(&[
            "DROP SCHEMA IF EXISTS ventas CASCADE",
            "CREATE SCHEMA ventas",
            "CREATE TABLE ventas.notas (id INT PRIMARY KEY, texto VARCHAR(20), foto BYTEA)",
            "CREATE UNIQUE INDEX por_texto ON ventas.notas (lower(texto), id)",
            "INSERT INTO ventas.notas VALUES (1, 'a', NULL), (2, 'b', NULL)",
        ])
        .await
        .unwrap();

    let tables = server.0.describe(ID.into(), text("comalli")).await.unwrap();
    let table = tables.iter().find(|table| table.name == "notas").unwrap();
    let columns = table.columns.iter();
    let columns: Vec<_> = columns
        .map(|c| (c.name.as_str(), c.data_type.as_str(), c.is_primary_key))
        .collect();
    let index = table.indexes.iter().find(|index| index.name == "por_texto");
    assert_eq!(table.schema.as_deref(), Some("ventas"));
    assert_eq!(
        columns,
        [
            ("id", "integer", true),
            ("texto", "character varying(20)", false),
            ("foto", "bytea", false)
        ]
    );
    assert_eq!(index.unwrap().columns, ["lower((texto)::text)", "id"]);

    let query = "SELECT texto AS t, id, foto FROM ventas.notas ORDER BY id";
    let page = server.run(query).await.unwrap();
    let table = page.editable.unwrap();
    assert_eq!(table.columns[0].name, "texto");
    assert!(table.columns[1].is_primary_key);
    assert!(table.columns[2].is_binary);
    let cell = |column: &str, value: &str| CellValue {
        column: column.into(),
        value: text(value),
    };
    let tricky = r"C:\'ñ🌮";
    let sql = update_row_sql(&RowEdit {
        dialect: SqlDialect::Postgres,
        table,
        changes: vec![cell("texto", tricky)],
        key: vec![cell("id", "1")],
    });
    assert_eq!(server.run(&sql).await.unwrap().affected_rows, Some(1));
    assert_eq!(server.run(query).await.unwrap().rows[0][0], text(tricky));

    for not_editable in [
        "SELECT id, upper(texto) FROM ventas.notas",
        "SELECT a.id, b.texto FROM ventas.notas a, ventas.notas b",
    ] {
        let page = server.run(not_editable).await.unwrap();
        assert_eq!(page.editable, None, "{not_editable}");
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn reads_a_full_row_and_exports_every_page() {
    let server = Server::open(true).await.unwrap();
    let query = "SELECT n AS id, repeat('ñ', 3000) AS texto, '{\"a\": [1]}'::json AS datos \
         FROM generate_series(1, 450) AS n ORDER BY n";
    let page = server.run(query).await.unwrap();
    let mut row = RowRequest {
        query: request(query),
        index: 1,
        columns: page.columns.clone(),
        cells: page.rows[1].clone(),
        row_id: String::new(),
    };

    let json = server.0.full_row(ID.into(), row.clone()).await.unwrap();
    let json: serde_json::Value = serde_json::from_str(&json.text).unwrap();
    row.cells[0] = text("7");
    let stale = server.0.full_row(ID.into(), row).await;
    let path = std::env::temp_dir().join("comalli-postgres.csv");
    let file = path.to_string_lossy().into_owned();
    let export = server.0.export_csv(ID.into(), request(query), vec![], file);
    let summary = export.await.unwrap();
    let contents = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();

    assert_eq!(
        (&json["id"], &json["datos"]["a"][0]),
        (&2.into(), &1.into())
    );
    assert_eq!(json["texto"].as_str().unwrap().chars().count(), 3000);
    assert_eq!(stale, Err(ConnectionError::RowChanged));
    assert_eq!((summary.rows, summary.is_truncated), (450, false));
    assert_eq!(contents.lines().count(), 451);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn many_databases_share_the_connection_limit() {
    let server = Server::open(false).await.unwrap();
    let existing = server.0.list_targets(ID.into()).await.unwrap();
    for number in 0..8 {
        let name = format!("reparto_{number}");
        if !existing.contains(&name) {
            server
                .run(&format!("CREATE DATABASE {name}"))
                .await
                .unwrap();
        }
    }
    let query = "SELECT current_database(), \
         (SELECT count(*) FROM pg_stat_activity WHERE datname LIKE 'reparto%')";

    let pages = (0..16).map(|number| {
        let target = format!("reparto_{}", number % 8);
        let request = QueryRequest {
            id: number.to_string(),
            target: Some(target.clone()),
            ..request(query)
        };
        async { (target, server.send(request).await.unwrap()) }
    });
    for (target, page) in futures_util::future::join_all(pages).await {
        assert_eq!(page.rows[0][0], Some(target));
        let open: usize = page.rows[0][1].as_deref().unwrap().parse().unwrap();
        assert!(open <= 5, "{open} conexiones");
    }
}
