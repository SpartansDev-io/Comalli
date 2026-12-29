//! Vaciado de Redis contra el servidor de `docker-compose.yml`. Usa bases propias
//! para no tocar las keys de las demás pruebas.

use std::sync::Arc;

use redis::aio::MultiplexedConnection;
use tenamaztli::{
    ConnectionConfig, ConnectionError, ConnectionManager, ConnectionObserver, Engine, PurgeRequest,
};

const ID: &str = "vaciado";
const PASSWORD: &str = "comalli-test";
/// Más de un lote de `SCAN`.
const GROUP_SIZE: usize = 2_500;

struct SilentObserver;

impl ConnectionObserver for SilentObserver {
    fn connection_closed_by_inactivity(&self, _id: String) {}
}

async fn seed(database: u8) -> redis::RedisResult<MultiplexedConnection> {
    let uri = format!("redis://:{PASSWORD}@127.0.0.1:36379/{database}");
    let mut connection = redis::Client::open(uri)?
        .get_multiplexed_async_connection()
        .await?;
    let mut pipeline = redis::pipe();
    pipeline.cmd("FLUSHDB");
    for index in 0..GROUP_SIZE {
        pipeline.cmd("SET").arg(format!("sesion:{index}")).arg("x");
    }
    pipeline.cmd("SET").arg("sesiones").arg("x");
    pipeline.cmd("SET").arg("a*b:1").arg("x");
    pipeline.cmd("SET").arg("axb:1").arg("x");
    pipeline.exec_async(&mut connection).await?;
    Ok(connection)
}

async fn size(connection: &mut MultiplexedConnection) -> redis::RedisResult<usize> {
    redis::cmd("DBSIZE").query_async(connection).await
}

async fn open(database: u8, read_only: bool) -> Result<ConnectionManager, ConnectionError> {
    let manager = ConnectionManager::new(Arc::new(SilentObserver));
    let config = ConnectionConfig {
        engine: Engine::Redis,
        host: "127.0.0.1".into(),
        port: 36379,
        password: Some(PASSWORD.into()),
        database: Some(database.to_string()),
        read_only,
        ..Default::default()
    };
    manager.connect(ID.into(), config).await?;
    Ok(manager)
}

async fn purge(manager: &ConnectionManager, pattern: Option<&str>) -> Result<u64, ConnectionError> {
    let request = PurgeRequest {
        id: "purga".into(),
        pattern: pattern.map(str::to_owned),
    };
    manager.purge(ID.into(), request).await
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn flushing_empties_only_the_database_of_the_connection() {
    let mut flushed = seed(11).await.unwrap();
    let mut other = seed(12).await.unwrap();
    let manager = open(11, false).await.unwrap();
    let total = GROUP_SIZE + 3;

    assert_eq!(manager.count_keys(ID.into()).await, Ok(total as u64));
    assert_eq!(purge(&manager, None).await, Ok(total as u64));

    assert_eq!(size(&mut flushed).await.unwrap(), 0);
    assert_eq!(size(&mut other).await.unwrap(), total);
    assert_eq!(purge(&manager, None).await, Ok(0));
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn deleting_a_group_keeps_every_other_key() {
    let mut connection = seed(13).await.unwrap();
    let manager = open(13, false).await.unwrap();

    assert_eq!(
        purge(&manager, Some("sesion:*")).await,
        Ok(GROUP_SIZE as u64)
    );
    assert_eq!(size(&mut connection).await.unwrap(), 3);

    // El patrón del grupo de `a*b:1`, tal como lo da el árbol.
    let groups = manager.list_targets(ID.into()).await.unwrap();
    assert_eq!(groups, [r"a\*b:*", "axb:*"]);
    assert_eq!(purge(&manager, Some(&groups[0])).await, Ok(1));
    assert_eq!(size(&mut connection).await.unwrap(), 2);

    assert!(purge(&manager, Some("")).await.is_err());
    assert_eq!(size(&mut connection).await.unwrap(), 2);
}

#[tokio::test]
#[ignore = "requiere docker-compose"]
async fn read_only_connections_never_purge() {
    let mut connection = seed(14).await.unwrap();
    let manager = open(14, true).await.unwrap();

    for pattern in [None, Some("sesion:*")] {
        assert_eq!(
            purge(&manager, pattern).await,
            Err(ConnectionError::ReadOnly)
        );
    }
    assert_eq!(size(&mut connection).await.unwrap(), GROUP_SIZE + 3);
}
