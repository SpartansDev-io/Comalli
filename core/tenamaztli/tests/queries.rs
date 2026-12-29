//! Consultas contra los servidores de `docker-compose.yml`. Se ejecutan con
//! `make test-integration`.

use std::sync::Arc;

use tenamaztli::{
    CellValue, ConnectionConfig, ConnectionError, ConnectionManager, ConnectionObserver, Engine,
    QueryPage, QueryRequest, RowEdit, RowRequest, SqlDialect, TransactionMode, update_row_sql,
};

const ID: &str = "consulta";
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
    async fn open(engine: Engine, read_only: bool) -> Result<Self, ConnectionError> {
        let (port, username, target) = match engine {
            Engine::MySql => (33306, Some("root"), Some("comalli")),
            Engine::Postgres => (35432, Some("postgres"), Some("comalli")),
            Engine::MongoDb => (37017, Some("root"), Some("tienda.pedidos")),
            Engine::Redis => (36379, None, None),
        };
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
        Ok(Self {
            manager,
            target: target.map(str::to_owned),
        })
    }

    async fn page(&self, text: &str, cursor: Option<String>) -> Result<QueryPage, ConnectionError> {
        let request = self.request(text, cursor);
        self.manager.query(ID.into(), request).await
    }

    fn request(&self, text: &str, cursor: Option<String>) -> QueryRequest {
        QueryRequest {
            id: text.into(),
            text: text.into(),
            target: self.target.clone(),
            cursor,
            ..Default::default()
        }
    }

    async fn run(&self, text: &str) -> Result<QueryPage, ConnectionError> {
        self.page(text, None).await
    }
}

fn text(value: &str) -> Option<String> {
    Some(value.into())
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_pages_through_two_hundred_rows_at_a_time() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    let numbers = "WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 450)
         SELECT i, i FROM n ORDER BY i DESC; ";

    let first = session.run(numbers).await.unwrap();
    let second = session
        .page(numbers, first.next_cursor.clone())
        .await
        .unwrap();
    let third = session.page(numbers, second.next_cursor).await.unwrap();

    assert_eq!(first.columns, ["i", "i"]);
    assert_eq!((first.rows.len(), second.rows.len()), (200, 200));
    assert_eq!(second.rows[0], [text("250"), text("250")]);
    assert_eq!((third.rows.len(), third.next_cursor), (50, None));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_respects_the_limit_of_the_query_itself() {
    let session = Session::open(Engine::MySql, false).await.unwrap();

    let page = session
        .run("SELECT table_name FROM information_schema.tables LIMIT 3; -- fin")
        .await
        .unwrap();

    assert_eq!((page.rows.len(), page.next_cursor), (3, None));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_writes_report_affected_rows() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session
        .run("DROP TABLE IF EXISTS escribible")
        .await
        .unwrap();
    session
        .run("CREATE TABLE escribible (id INT, dia DATE, foto BLOB)")
        .await
        .unwrap();

    let insert = "INSERT INTO escribible VALUES (1, '2026-12-28', 0xFF00), (2, NULL, NULL)";
    let written = session.run(insert).await.unwrap();
    let updated = session
        .run("WITH x AS (SELECT 1 AS id) UPDATE escribible JOIN x USING (id) SET foto = 0xFF01")
        .await
        .unwrap();
    let read = session.run("SELECT * FROM escribible ORDER BY id").await;

    assert_eq!(written.affected_rows, Some(2));
    assert_eq!(updated.affected_rows, Some(1));
    assert_eq!(
        read.unwrap().rows,
        [
            vec![text("1"), text("2026-12-28"), text("0xff01")],
            vec![text("2"), None, None]
        ]
    );
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_read_only_connection_cannot_be_tricked_into_writing() {
    let writer = Session::open(Engine::MySql, false).await.unwrap();
    writer.run("DROP TABLE IF EXISTS protegida").await.unwrap();
    writer.run("CREATE TABLE protegida (id INT)").await.unwrap();
    writer
        .run("INSERT INTO protegida VALUES (1)")
        .await
        .unwrap();
    writer.run("DROP FUNCTION IF EXISTS borra").await.unwrap();
    writer
        .run(
            "CREATE FUNCTION borra() RETURNS INT DETERMINISTIC MODIFIES SQL DATA
             BEGIN DELETE FROM protegida; RETURN 1; END",
        )
        .await
        .unwrap();
    let reader = Session::open(Engine::MySql, true).await.unwrap();

    for direct in [
        "DELETE FROM protegida",
        "SET SESSION TRANSACTION READ WRITE",
        "/*! DELETE FROM protegida */",
        "WITH x AS (SELECT 1) DELETE FROM protegida",
    ] {
        let outcome = reader.run(direct).await;
        assert_eq!(outcome, Err(ConnectionError::ReadOnly), "{direct}");
    }
    for disguised in [
        "SELECT 1; DELETE FROM protegida",
        "SELECT 1) LIMIT 1; DELETE FROM protegida; (SELECT 1",
        "SHOW TABLES; DELETE FROM protegida",
        "SELECT borra()",
        "SELECT 1 INTO OUTFILE '/tmp/comalli'",
    ] {
        let outcome = reader.run(disguised).await;
        assert!(
            matches!(outcome, Err(ConnectionError::Server { .. })),
            "{disguised}: {outcome:?}"
        );
    }

    let survivors = reader.run("SELECT * FROM protegida").await.unwrap();
    assert_eq!(survivors.rows.len(), 1);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_lists_databases_and_paginates_listings() {
    let session = Session::open(Engine::MySql, false).await.unwrap();

    let databases = session.manager.list_targets(ID.into()).await.unwrap();
    let first = session.run("SHOW VARIABLES").await.unwrap();
    let second = session
        .page("SHOW VARIABLES", first.next_cursor.clone())
        .await
        .unwrap();

    assert!(databases.contains(&"comalli".into()));
    assert_eq!(first.rows.len(), 200);
    assert_ne!(first.rows[0], second.rows[0]);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_cancelling_stops_the_query_in_the_server() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    let slow = "SELECT SLEEP(20) AS comalli_lenta";
    let start = std::time::Instant::now();

    let (outcome, ()) = tokio::join!(session.run(slow), async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        session.manager.cancel_query(slow.into());
    });
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let running = session
        .run("SELECT info FROM information_schema.processlist WHERE info LIKE '%SLEEP(20)%' AND id <> CONNECTION_ID()")
        .await
        .unwrap();

    assert_eq!(outcome, Err(ConnectionError::Cancelled));
    assert!(running.rows.is_empty(), "{running:?}");
    assert!(start.elapsed().as_secs() < 5);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_describes_tables_with_their_columns() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session.run("DROP TABLE IF EXISTS descrita").await.unwrap();
    session
        .run("CREATE TABLE descrita (id INT PRIMARY KEY, nota VARCHAR(20), UNIQUE por_nota (nota, id))")
        .await
        .unwrap();

    let tables = session
        .manager
        .describe(ID.into(), session.target.clone())
        .await
        .unwrap();

    let table = tables
        .iter()
        .find(|table| table.name == "descrita")
        .unwrap();
    let index = table.indexes.iter().find(|index| index.name == "por_nota");
    assert_eq!(index.unwrap().columns, ["nota", "id"]);
    assert!(index.unwrap().is_unique);
    let columns: Vec<_> = table
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.data_type.as_str(), c.is_primary_key))
        .collect();
    assert_eq!(
        columns,
        [("id", "int", true), ("nota", "varchar(20)", false)]
    );
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_transactions_hold_every_query_until_they_end() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session.run("DROP TABLE IF EXISTS saldos").await.unwrap();
    session
        .run("CREATE TABLE saldos (id INT PRIMARY KEY, monto INT)")
        .await
        .unwrap();
    session
        .run("INSERT INTO saldos VALUES (1, 10), (2, 20)")
        .await
        .unwrap();
    let is_open = || session.manager.has_open_transaction(ID.into());
    let end = |commit| session.manager.end_transaction(ID.into(), commit);
    assert!(!is_open().await);

    session.run("BEGIN").await.unwrap();
    let deleted = session
        .run("DELETE FROM saldos WHERE id = 1")
        .await
        .unwrap();
    assert_eq!(deleted.affected_rows, Some(1));
    assert!(session.run("SELECT nada FROM saldos").await.is_err());
    assert!(is_open().await);
    end(false).await.unwrap();
    assert_eq!(
        session
            .run("SELECT id FROM saldos")
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
    assert_eq!(end(true).await, Err(ConnectionError::TransactionLost));

    session.run("START TRANSACTION").await.unwrap();
    session
        .run("DELETE FROM saldos WHERE id = 1")
        .await
        .unwrap();
    end(true).await.unwrap();
    assert_eq!(
        session
            .run("SELECT id FROM saldos")
            .await
            .unwrap()
            .rows
            .len(),
        1
    );

    // Un cambio de estructura confirma de forma implícita.
    session.run("BEGIN").await.unwrap();
    session
        .run("ALTER TABLE saldos ADD nota INT")
        .await
        .unwrap();
    assert!(!is_open().await);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_never_writes_outside_the_expected_transaction() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session.run("DROP TABLE IF EXISTS esperada").await.unwrap();
    session
        .run("CREATE TABLE esperada (id INT PRIMARY KEY)")
        .await
        .unwrap();
    session
        .run("INSERT INTO esperada VALUES (1), (2)")
        .await
        .unwrap();
    let run = |text: &str, transaction| {
        let request = QueryRequest {
            id: text.into(),
            text: text.into(),
            target: session.target.clone(),
            transaction,
            ..Default::default()
        };
        session.manager.query(ID.into(), request)
    };
    let is_open = || session.manager.has_open_transaction(ID.into());
    let delete = "DELETE FROM esperada WHERE id = 1";

    let lost = run(delete, TransactionMode::Required).await;
    assert_eq!(lost, Err(ConnectionError::TransactionLost));
    assert_eq!(
        session
            .run("SELECT * FROM esperada")
            .await
            .unwrap()
            .rows
            .len(),
        2
    );

    let nothing = run("DELETE FROM esperada WHERE id = 9", TransactionMode::Ensure).await;
    assert!(!nothing.unwrap().started_transaction);
    assert!(
        run("DELETE FROM no_existe", TransactionMode::Ensure)
            .await
            .is_err()
    );
    assert!(!is_open().await);

    // Dos paneles a la vez comparten la transacción en lugar de confirmar la ajena.
    let other = "DELETE FROM esperada WHERE id = 2";
    let (first, second) = tokio::join!(
        run(delete, TransactionMode::Ensure),
        run(other, TransactionMode::Ensure)
    );
    let started = [first.unwrap(), second.unwrap()].map(|page| page.started_transaction);
    assert_eq!(started.iter().filter(|started| **started).count(), 1);
    session
        .manager
        .end_transaction(ID.into(), false)
        .await
        .unwrap();
    assert_eq!(
        session
            .run("SELECT * FROM esperada")
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_cancelling_inside_a_transaction_undoes_it() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session.run("DROP TABLE IF EXISTS cancelada").await.unwrap();
    session
        .run("CREATE TABLE cancelada (id INT PRIMARY KEY)")
        .await
        .unwrap();
    session.run("BEGIN").await.unwrap();
    session
        .run("INSERT INTO cancelada VALUES (1)")
        .await
        .unwrap();
    let slow = "SELECT SLEEP(15)";

    let (outcome, ()) = tokio::join!(session.run(slow), async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        session.manager.cancel_query(slow.into());
    });

    assert_eq!(outcome, Err(ConnectionError::Cancelled));
    assert!(!session.manager.has_open_transaction(ID.into()).await);
    assert!(
        session
            .run("SELECT * FROM cancelada")
            .await
            .unwrap()
            .rows
            .is_empty()
    );
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_edits_a_cell_identified_by_its_primary_key() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session.run("DROP TABLE IF EXISTS notas").await.unwrap();
    session
        .run("CREATE TABLE notas (id INT PRIMARY KEY, texto TEXT, foto BLOB, dia DATE)")
        .await
        .unwrap();
    session
        .run("INSERT INTO notas VALUES (1, 'a', X'00', '2026-01-02'), (2, 'b', NULL, NULL)")
        .await
        .unwrap();

    let page = session
        .run("SELECT id, texto AS t, foto, dia FROM notas n")
        .await
        .unwrap();
    let table = page.editable.unwrap();
    let columns: Vec<_> = table
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.is_primary_key, c.is_binary))
        .collect();
    assert_eq!(
        columns,
        [
            ("id", true, false),
            ("texto", false, false),
            ("foto", false, true),
            ("dia", false, false)
        ]
    );

    let cell = |column: &str, value: &str| CellValue {
        column: column.into(),
        value: text(value),
    };
    let tricky = r"C:\'ñ🌮";
    let sql = update_row_sql(&RowEdit {
        dialect: SqlDialect::MySql,
        table,
        changes: vec![cell("texto", tricky)],
        key: vec![cell("id", "1")],
    });
    assert_eq!(session.run(&sql).await.unwrap().affected_rows, Some(1));
    let texts = session
        .run("SELECT texto FROM notas ORDER BY id")
        .await
        .unwrap();
    assert_eq!(texts.rows, [[text(tricky)], [text("b")]]);

    for not_editable in [
        "SELECT id, UPPER(texto) FROM notas",
        "SELECT a.id, b.texto FROM notas a JOIN notas b",
        "SELECT id, texto FROM notas UNION SELECT id, texto FROM notas",
    ] {
        let page = session.run(not_editable).await.unwrap();
        assert_eq!(page.editable, None, "{not_editable}");
    }
}

fn full_row(page: &QueryPage, index: u32, query: QueryRequest) -> RowRequest {
    RowRequest {
        query,
        index,
        columns: page.columns.clone(),
        cells: page.rows[index as usize].clone(),
        row_id: String::new(),
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mysql_reads_a_full_row_and_exports_every_page() {
    let session = Session::open(Engine::MySql, false).await.unwrap();
    session.run("DROP TABLE IF EXISTS largas").await.unwrap();
    session
        .run("CREATE TABLE largas (id INT PRIMARY KEY, texto TEXT, datos JSON)")
        .await
        .unwrap();
    session
        .run(
            r#"INSERT INTO largas
               WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 450)
               SELECT i, IF(i = 201, REPEAT('ñ', 3000), NULL), '{"a": [1]}' FROM n"#,
        )
        .await
        .unwrap();
    let query = session.request("SELECT * FROM largas ORDER BY id", Some("200".into()));
    let page = session
        .manager
        .query(ID.into(), query.clone())
        .await
        .unwrap();

    let request = full_row(&page, 0, query.clone());
    let json = session.manager.full_row(ID.into(), request).await.unwrap();
    let json: serde_json::Value = serde_json::from_str(&json.text).unwrap();
    assert_eq!(json["id"], 201);
    assert_eq!(json["texto"].as_str().unwrap().chars().count(), 3000);
    assert_eq!(json["datos"]["a"][0], 1);

    let mut stale = full_row(&page, 0, query.clone());
    stale.cells[0] = text("7");
    let outcome = session.manager.full_row(ID.into(), stale).await;
    assert_eq!(outcome, Err(ConnectionError::RowChanged));

    let path = std::env::temp_dir().join("comalli-exportacion.csv");
    let file = path.to_string_lossy().into_owned();
    let export = |request| {
        session
            .manager
            .export_csv(ID.into(), request, vec![], file.clone())
    };
    let summary = export(query).await.unwrap();
    let contents = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!((summary.rows, summary.is_truncated), (450, false));
    assert_eq!(contents.lines().count(), 451);
    assert_eq!(contents.lines().nth(1), Some(r#"1,,"{""a"": [1]}""#));

    let write = session.request("DELETE FROM largas", None);
    assert!(export(write).await.is_err());
    assert_eq!(
        session
            .run("SELECT id FROM largas")
            .await
            .unwrap()
            .rows
            .len(),
        200
    );
}

async fn seed_mongo() -> mongodb::error::Result<()> {
    let uri = format!("mongodb://root:{PASSWORD}@127.0.0.1:37017");
    let client = mongodb::Client::with_uri_str(uri).await?;
    let orders = client
        .database("tienda")
        .collection::<mongodb::bson::Document>("pedidos");
    orders.drop().await?;
    let documents = (0..450).map(|n| mongodb::bson::doc! { "folio": n, "pagado": n % 2 == 0 });
    orders.insert_many(documents).await?;
    client.shutdown().await;
    Ok(())
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_filters_and_paginates_a_collection() {
    seed_mongo().await.unwrap();
    let session = Session::open(Engine::MongoDb, true).await.unwrap();

    let targets = session.manager.list_targets(ID.into()).await.unwrap();
    let fields = session.manager.describe(ID.into(), session.target.clone());
    let fields = fields.await.unwrap();
    let first = session.run(r#"{"pagado": true}"#).await.unwrap();
    let second = session
        .page(r#"{"pagado": true}"#, first.next_cursor.clone())
        .await
        .unwrap();
    let unquoted = session.run("{pagado: true}").await.unwrap();
    let invalid = session.run("{pagado: si}").await;
    let request = session.request(r#"{"pagado": true}"#, None);
    let json = full_row(&first, 1, request.clone());
    let json = session.manager.full_row(ID.into(), json).await.unwrap();
    let path = std::env::temp_dir().join("comalli-mongo.csv");
    let file = path.to_string_lossy().into_owned();
    let columns = vec!["folio".into(), "nada".into()];
    let export = session
        .manager
        .export_csv(ID.into(), request, columns, file);
    let summary = export.await.unwrap();
    let csv = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();

    assert!(targets.contains(&"tienda.pedidos".into()));
    assert_eq!(fields[0].columns.len(), 3);
    assert_eq!(fields[0].indexes[0].columns, ["_id"]);
    assert_eq!(first.columns, ["_id", "folio", "pagado"]);
    assert_eq!(first.rows[1][1..], [text("2"), text("true")]);
    assert_eq!((first.rows.len(), second.rows.len()), (200, 25));
    assert_eq!(second.next_cursor, None);
    assert_eq!(unquoted, first);
    assert!(json.text.contains("\"folio\": 2"), "{json:?}");
    assert_eq!(summary.rows, 225);
    assert_eq!(csv.lines().nth(2), Some("2,"));
    assert!(matches!(invalid, Err(ConnectionError::InvalidQuery { .. })));
}

async fn seed_redis() -> redis::RedisResult<()> {
    let uri = format!("redis://:{PASSWORD}@127.0.0.1:36379");
    let mut connection = redis::Client::open(uri)?
        .get_multiplexed_async_connection()
        .await?;
    let mut pipeline = redis::pipe();
    for n in 0..1_000 {
        pipeline.cmd("SET").arg(format!("visita:{n}")).arg(n);
    }
    pipeline.cmd("SETEX").arg("sesion:1").arg(3600).arg("ana");
    pipeline.cmd("DEL").arg("cola:1");
    pipeline.cmd("RPUSH").arg("cola:1").arg("a").arg("b");
    pipeline.exec_async(&mut connection).await
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn redis_scans_every_key_and_shows_type_ttl_and_preview() {
    seed_redis().await.unwrap();
    let session = Session::open(Engine::Redis, true).await.unwrap();

    let mut keys = std::collections::HashSet::new();
    let mut cursor = None;
    loop {
        let page = session.page("visita:*", cursor).await.unwrap();
        assert!(page.rows.len() < 600, "{}", page.rows.len());
        keys.extend(page.rows.into_iter().map(|row| row[0].clone()));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let session_key = session.run("sesion:*").await.unwrap();
    let queue = session.run("cola:*").await.unwrap();

    assert_eq!(keys.len(), 1_000);
    assert_eq!(session_key.rows[0][1], text("string"));
    assert!(session_key.rows[0][2].as_deref() > Some("3500 s"));
    assert_eq!(session_key.rows[0][3], text("ana"));
    assert_eq!(
        queue.rows[0][1..],
        [text("list"), text("sin expiración"), text("2 elementos")]
    );
}
