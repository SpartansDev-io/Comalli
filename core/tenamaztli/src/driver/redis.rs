use async_trait::async_trait;
use redis::aio::MultiplexedConnection;
use redis::{
    AsyncConnectionConfig, Client, ConnectionAddr, ErrorKind, InfoDict, IntoConnectionInfo,
    RedisConnectionInfo, RedisError,
};

use super::slot::Slot;
use super::{CONNECT_TIMEOUT, DatabaseDriver};
use crate::config::ConnectionConfig;
use crate::error::{ConnectionError, Result};

/// Usa un solo socket: el cliente multiplexa todos los comandos sobre él.
pub struct RedisDriver {
    config: ConnectionConfig,
    connection: Slot<MultiplexedConnection>,
}

impl RedisDriver {
    pub fn new(config: ConnectionConfig) -> Self {
        Self {
            config,
            connection: Slot::empty(),
        }
    }

    fn address(&self) -> ConnectionAddr {
        let host = self.config.host.clone();
        let port = self.config.port;
        if self.config.use_tls {
            ConnectionAddr::TcpTls {
                host,
                port,
                insecure: false,
                tls_params: None,
            }
        } else {
            ConnectionAddr::Tcp(host, port)
        }
    }

    fn database_index(&self) -> Result<i64> {
        let Some(database) = &self.config.database else {
            return Ok(0);
        };
        database
            .parse()
            .map_err(|_| ConnectionError::InvalidConfig {
                detail: "la base de datos de Redis debe ser un número".into(),
            })
    }

    fn client(&self) -> Result<Client> {
        let mut settings = RedisConnectionInfo::default().set_db(self.database_index()?);
        if let Some(username) = &self.config.username {
            settings = settings.set_username(username);
        }
        if let Some(password) = &self.config.password {
            settings = settings.set_password(password);
        }
        let connection_info = self
            .address()
            .into_connection_info()?
            .set_redis_settings(settings);
        Ok(Client::open(connection_info)?)
    }
}

#[async_trait]
impl DatabaseDriver for RedisDriver {
    async fn connect(&self) -> Result<()> {
        let config = AsyncConnectionConfig::new()
            .set_connection_timeout(Some(CONNECT_TIMEOUT))
            .set_response_timeout(Some(CONNECT_TIMEOUT));
        let connection = self
            .client()?
            .get_multiplexed_async_connection_with_config(&config)
            .await?;
        self.connection.set(connection);
        self.ping().await
    }

    async fn ping(&self) -> Result<()> {
        let mut connection = self.connection.get()?;
        Ok(redis::cmd("PING").exec_async(&mut connection).await?)
    }

    async fn server_version(&self) -> Result<String> {
        let mut connection = self.connection.get()?;
        let info: InfoDict = redis::cmd("INFO")
            .arg("server")
            .query_async(&mut connection)
            .await?;
        info.get("redis_version")
            .ok_or_else(|| ConnectionError::Server {
                detail: "Redis no devolvió su versión".into(),
            })
    }

    async fn disconnect(&self) {
        // El socket se cierra al soltar el último handle.
        drop(self.connection.take());
    }
}

impl From<RedisError> for ConnectionError {
    fn from(error: RedisError) -> Self {
        let detail = error.to_string();
        match error.kind() {
            ErrorKind::AuthenticationFailed => Self::Authentication { detail },
            ErrorKind::InvalidClientConfig => Self::InvalidConfig { detail },
            ErrorKind::Io => Self::Unreachable { detail },
            _ => Self::Server { detail },
        }
    }
}
