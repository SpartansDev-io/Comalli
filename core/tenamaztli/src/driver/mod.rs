mod mongo;
mod mysql;
mod redis;
mod slot;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use crate::config::{ConnectionConfig, Engine};
use crate::error::Result;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Los sockets se abren solo si hay operaciones simultáneas que los necesiten.
pub const MAX_CONNECTIONS_PER_SERVER: usize = 5;
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Contrato común de los motores. Crear un driver no abre sockets: eso ocurre
/// en `connect`. Entre todos sus sockets no puede pasar de
/// `MAX_CONNECTIONS_PER_SERVER`.
#[async_trait]
pub trait DatabaseDriver: Send + Sync {
    async fn connect(&self) -> Result<()>;
    async fn ping(&self) -> Result<()>;
    async fn server_version(&self) -> Result<String>;
    async fn disconnect(&self);
}

pub fn create_driver(config: ConnectionConfig) -> Arc<dyn DatabaseDriver> {
    match config.engine {
        Engine::MySql => Arc::new(mysql::MySqlDriver::new(config)),
        Engine::MongoDb => Arc::new(mongo::MongoDriver::new(config)),
        Engine::Redis => Arc::new(redis::RedisDriver::new(config)),
    }
}
