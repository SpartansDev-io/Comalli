use async_trait::async_trait;
use mysql_async::prelude::Queryable;
use mysql_async::{Error, OptsBuilder, Pool, PoolConstraints, PoolOpts, SslOpts};

use super::slot::Slot;
use super::{DatabaseDriver, IDLE_TIMEOUT};
use crate::config::ConnectionConfig;
use crate::error::{ConnectionError, Result};

const POOL_LIMITS: (usize, usize) = (0, 2);
/// `ER_DBACCESS_DENIED`, `ER_ACCESS_DENIED` y `ER_ACCESS_DENIED_NO_PASSWORD`.
const ACCESS_DENIED_CODES: [u16; 3] = [1044, 1045, 1698];

pub struct MySqlDriver {
    config: ConnectionConfig,
    pool: Slot<Pool>,
}

impl MySqlDriver {
    pub fn new(config: ConnectionConfig) -> Self {
        Self {
            config,
            pool: Slot::empty(),
        }
    }

    fn options(&self) -> Result<OptsBuilder> {
        let (min, max) = POOL_LIMITS;
        let limits =
            PoolConstraints::new(min, max).ok_or_else(|| ConnectionError::InvalidConfig {
                detail: "límites de pool inválidos".into(),
            })?;
        let pool_options = PoolOpts::default()
            .with_constraints(limits)
            // Por defecto es cero: cada operación abriría un socket nuevo.
            .with_inactive_connection_ttl(IDLE_TIMEOUT);
        let config = &self.config;
        Ok(OptsBuilder::default()
            .ip_or_hostname(&config.host)
            .tcp_port(config.port)
            .user(config.username.as_ref())
            .pass(config.password.as_ref())
            .db_name(config.database.as_ref())
            // Sin esto el driver abre un segundo socket para migrar a uno Unix.
            .prefer_socket(false)
            .ssl_opts(config.use_tls.then(SslOpts::default))
            .pool_opts(pool_options))
    }
}

#[async_trait]
impl DatabaseDriver for MySqlDriver {
    async fn connect(&self) -> Result<()> {
        self.pool.set(Pool::new(self.options()?));
        self.ping().await
    }

    async fn ping(&self) -> Result<()> {
        let mut connection = self.pool.get()?.get_conn().await?;
        Ok(connection.ping().await?)
    }

    async fn server_version(&self) -> Result<String> {
        let mut connection = self.pool.get()?.get_conn().await?;
        connection
            .query_first("SELECT VERSION()")
            .await?
            .ok_or_else(|| ConnectionError::Server {
                detail: "MySQL no devolvió su versión".into(),
            })
    }

    async fn disconnect(&self) {
        if let Some(pool) = self.pool.take() {
            // Un fallo al despedirse no es accionable: el socket ya se soltó.
            let _ = pool.disconnect().await;
        }
    }
}

impl From<Error> for ConnectionError {
    fn from(error: Error) -> Self {
        let detail = error.to_string();
        match error {
            Error::Server(server) if ACCESS_DENIED_CODES.contains(&server.code) => {
                Self::Authentication { detail }
            }
            Error::Server(_) => Self::Server { detail },
            Error::Url(_) => Self::InvalidConfig { detail },
            Error::Io(_) | Error::Driver(_) | Error::Other(_) => Self::Unreachable { detail },
        }
    }
}
