//! Pruebas contra los servidores de `docker-compose.yml`. Se ejecutan con
//! `make test-integration`.

use std::sync::Arc;

use mongodb::bson::doc;
use mysql_async::prelude::Queryable;
use tenamaztli::{
    ConnectionConfig, ConnectionError, ConnectionManager, ConnectionObserver, Engine,
    mongo_uri_config,
};
use tokio::net::TcpListener;
use tokio::task::JoinSet;

const PASSWORD: &str = "comalli-test";
const MAX_CONNECTIONS_PER_SERVER: usize = 5;
const SIMULTANEOUS_PINGS: usize = 40;

struct SilentObserver;

impl ConnectionObserver for SilentObserver {
    fn connection_closed_by_inactivity(&self, _id: String) {}
}

fn manager() -> ConnectionManager {
    ConnectionManager::new(Arc::new(SilentObserver))
}

fn config(engine: Engine) -> ConnectionConfig {
    let (port, username) = match engine {
        Engine::MySql => (33306, Some("root")),
        Engine::Postgres => (35432, Some("postgres")),
        Engine::MongoDb => (37017, Some("root")),
        Engine::Redis => (36379, None),
    };
    ConnectionConfig {
        engine,
        host: "127.0.0.1".into(),
        port,
        username: username.map(str::to_owned),
        password: Some(PASSWORD.into()),
        ..Default::default()
    }
}

async fn mysql_connections() -> mysql_async::Result<usize> {
    let options = mysql_async::OptsBuilder::default()
        .ip_or_hostname("127.0.0.1")
        .tcp_port(33306)
        .user(Some("root"))
        .pass(Some(PASSWORD))
        .prefer_socket(false);
    let mut probe = mysql_async::Conn::new(options).await?;
    let count: Option<usize> = probe
        .query_first(
            "SELECT COUNT(*) FROM information_schema.processlist \
             WHERE user = 'root' AND id <> CONNECTION_ID()",
        )
        .await?;
    probe.disconnect().await?;
    Ok(count.unwrap_or_default())
}

async fn postgres_connections() -> Result<i64, tokio_postgres::Error> {
    let uri = format!("host=127.0.0.1 port=35432 user=postgres password={PASSWORD}");
    let (probe, socket) = tokio_postgres::connect(&uri, tokio_postgres::NoTls).await?;
    tokio::spawn(socket);
    let query = "SELECT count(*) FROM pg_stat_activity WHERE application_name = 'Comalli'";
    probe.query_one(query, &[]).await?.try_get(0)
}

async fn mongo_connections() -> mongodb::error::Result<usize> {
    let uri = format!("mongodb://root:{PASSWORD}@127.0.0.1:37017");
    let probe = mongodb::Client::with_uri_str(uri).await?;
    let mut operations = probe
        .database("admin")
        .aggregate([
            doc! { "$currentOp": { "allUsers": true, "idleConnections": true } },
            doc! { "$match": { "appName": "Comalli" } },
            doc! { "$group": { "_id": "$connectionId" } },
            doc! { "$limit": 100 },
        ])
        .await?;
    let mut count = 0;
    while operations.advance().await? {
        count += 1;
    }
    // `shutdown` espera a que se suelten los cursores vivos.
    drop(operations);
    probe.shutdown().await;
    Ok(count)
}

async fn redis_connections() -> redis::RedisResult<usize> {
    let uri = format!("redis://:{PASSWORD}@127.0.0.1:36379");
    let mut probe = redis::Client::open(uri)?
        .get_multiplexed_async_connection()
        .await?;
    let clients: String = redis::cmd("CLIENT")
        .arg("LIST")
        .query_async(&mut probe)
        .await?;
    Ok(clients.lines().count() - 1)
}

/// Fuerza a cada driver a abrir tantos sockets como se permita.
async fn ping_simultaneously(manager: &Arc<ConnectionManager>) -> Result<(), ConnectionError> {
    let mut pings = JoinSet::new();
    for id in ["mysql", "postgres", "mongo", "redis"].repeat(SIMULTANEOUS_PINGS) {
        let manager = Arc::clone(manager);
        pings.spawn(async move { manager.ping(id.into()).await });
    }
    pings
        .join_all()
        .await
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map(drop)
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn every_engine_stays_connected_at_once_within_the_limit() {
    let manager = Arc::new(manager());
    for (id, engine, version) in [
        ("mysql", Engine::MySql, "9.7"),
        ("postgres", Engine::Postgres, "18."),
        ("mongo", Engine::MongoDb, "9.0"),
        ("redis", Engine::Redis, "8.12"),
    ] {
        let info = manager.connect(id.into(), config(engine)).await.unwrap();
        assert!(info.version.starts_with(version), "{info:?}");
        assert!(info.latency_ms > 0.0);
    }

    ping_simultaneously(&manager).await.unwrap();

    let open = [
        mysql_connections().await.unwrap(),
        postgres_connections().await.unwrap().try_into().unwrap(),
        mongo_connections().await.unwrap(),
        redis_connections().await.unwrap(),
    ];
    println!("sockets por servidor [mysql, postgres, mongo, redis]: {open:?}");
    assert!(
        open.iter()
            .all(|count| (1..=MAX_CONNECTIONS_PER_SERVER).contains(count)),
        "sockets por servidor: {open:?}"
    );

    for id in ["mysql", "postgres", "mongo", "redis"] {
        manager.disconnect(id.into()).await;
        assert_eq!(
            manager.ping(id.into()).await,
            Err(ConnectionError::NotConnected)
        );
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn wrong_password_is_reported_as_authentication_error() {
    for engine in [
        Engine::MySql,
        Engine::Postgres,
        Engine::MongoDb,
        Engine::Redis,
    ] {
        let mut config = config(engine);
        config.password = Some("incorrecta".into());

        let error = manager().test_connection(config).await.unwrap_err();

        assert!(
            matches!(error, ConnectionError::Authentication { .. }),
            "{engine:?}: {error:?}"
        );
        assert!(!error.to_string().contains("incorrecta"));
    }
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn mongo_uri_authenticates_against_its_own_database() {
    const DATABASE: &str = "comalli_uri";
    let uri = format!("mongodb://root:{PASSWORD}@127.0.0.1:37017");
    let admin = mongodb::Client::with_uri_str(uri).await.unwrap();
    let database = admin.database(DATABASE);
    database
        .run_command(doc! { "createUser": "ana", "pwd": "p@ss", "roles": ["readWrite"] })
        .await
        .unwrap();

    let uri = format!("mongodb://ana:p%40ss@127.0.0.1:37017/{DATABASE}");
    let accepted = manager()
        .test_connection(mongo_uri_config(&uri).unwrap())
        .await;
    let wrong_source = mongo_uri_config(&format!("{uri}?authSource=admin")).unwrap();
    let rejected = manager().test_connection(wrong_source).await;
    database
        .run_command(doc! { "dropUser": "ana" })
        .await
        .unwrap();

    accepted.unwrap();
    let Err(ConnectionError::Authentication { detail }) = rejected else {
        panic!("se esperaba un error de credenciales: {rejected:?}");
    };
    assert!(detail.contains("«admin»"), "{detail}");
}

#[tokio::test]
async fn closed_port_is_reported_as_unreachable() {
    let free_port = TcpListener::bind("127.0.0.1:0")
        .await
        .and_then(|listener| listener.local_addr())
        .unwrap()
        .port();
    for engine in [
        Engine::MySql,
        Engine::Postgres,
        Engine::MongoDb,
        Engine::Redis,
    ] {
        let mut config = config(engine);
        config.port = free_port;

        let error = manager().test_connection(config).await.unwrap_err();

        assert!(
            matches!(error, ConnectionError::Unreachable { .. }),
            "{engine:?}: {error:?}"
        );
    }
}

#[tokio::test]
async fn redis_rejects_a_non_numeric_database() {
    let mut config = config(Engine::Redis);
    config.database = Some("ventas".into());

    let error = manager().test_connection(config).await.unwrap_err();

    assert!(matches!(error, ConnectionError::InvalidConfig { .. }));
}
