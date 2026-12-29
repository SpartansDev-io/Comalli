use std::time::Duration;

use async_trait::async_trait;
use mongodb::Client;
use mongodb::bson::{Document, doc};
use mongodb::error::{Error, ErrorKind};
use mongodb::options::{
    ClientOptions, Credential, ServerAddress, ServerMonitoringMode, Tls, TlsOptions,
};

use super::slot::Slot;
use super::{DatabaseDriver, IDLE_TIMEOUT, MAX_CONNECTIONS_PER_SERVER};
use crate::config::ConnectionConfig;
use crate::error::{ConnectionError, Result};

const APP_NAME: &str = "Comalli";
const DEFAULT_AUTH_DATABASE: &str = "admin";
/// Menor que `CONNECT_TIMEOUT` para que el driver alcance a informar la causa
/// real en lugar de un simple tiempo agotado.
const SERVER_SELECTION_TIMEOUT: Duration = Duration::from_secs(4);
/// El driver abre un socket de monitoreo aparte del pool, y también cuenta.
const MAX_POOL_SIZE: u32 = MAX_CONNECTIONS_PER_SERVER as u32 - 1;

pub struct MongoDriver {
    config: ConnectionConfig,
    client: Slot<Client>,
}

impl MongoDriver {
    pub fn new(config: ConnectionConfig) -> Self {
        Self {
            config,
            client: Slot::empty(),
        }
    }

    fn auth_database(&self) -> &str {
        self.config
            .database
            .as_deref()
            .unwrap_or(DEFAULT_AUTH_DATABASE)
    }

    fn credential(&self) -> Option<Credential> {
        let username = self.config.username.clone()?;
        Some(
            Credential::builder()
                .username(username)
                .password(self.config.password.clone())
                .source(self.auth_database().to_owned())
                .build(),
        )
    }

    fn options(&self) -> ClientOptions {
        let address = ServerAddress::Tcp {
            host: self.config.host.clone(),
            port: Some(self.config.port),
        };
        let mut options = ClientOptions::builder()
            .hosts(vec![address])
            .app_name(APP_NAME.to_owned())
            .direct_connection(true)
            .max_pool_size(MAX_POOL_SIZE)
            .max_idle_time(IDLE_TIMEOUT)
            // El modo streaming abriría otro socket para medir el RTT.
            .server_monitoring_mode(ServerMonitoringMode::Poll)
            .connect_timeout(SERVER_SELECTION_TIMEOUT)
            .server_selection_timeout(SERVER_SELECTION_TIMEOUT)
            .build();
        options.credential = self.credential();
        options.tls = self
            .config
            .use_tls
            .then(|| Tls::Enabled(TlsOptions::default()));
        options
    }

    async fn run(&self, command: Document) -> Result<Document> {
        let client = self.client.get()?;
        Ok(client
            .database(self.auth_database())
            .run_command(command)
            .await?)
    }
}

#[async_trait]
impl DatabaseDriver for MongoDriver {
    async fn connect(&self) -> Result<()> {
        self.client.set(Client::with_options(self.options())?);
        self.ping().await
    }

    async fn ping(&self) -> Result<()> {
        self.run(doc! { "ping": 1 }).await.map(drop)
    }

    async fn server_version(&self) -> Result<String> {
        let build_info = self.run(doc! { "buildInfo": 1 }).await?;
        build_info
            .get_str("version")
            .map(str::to_owned)
            .map_err(|error| ConnectionError::Server {
                detail: error.to_string(),
            })
    }

    async fn disconnect(&self) {
        if let Some(client) = self.client.take() {
            client.shutdown().await;
        }
    }
}

impl From<Error> for ConnectionError {
    fn from(error: Error) -> Self {
        let detail = error.kind.to_string();
        match *error.kind {
            ErrorKind::Authentication { .. } => Self::Authentication { detail },
            ErrorKind::InvalidArgument { .. } | ErrorKind::InvalidTlsConfig { .. } => {
                Self::InvalidConfig { detail }
            }
            ErrorKind::Io(_)
            | ErrorKind::DnsResolve { .. }
            | ErrorKind::ServerSelection { .. }
            | ErrorKind::ConnectionPoolCleared { .. } => Self::Unreachable { detail },
            _ => Self::Server { detail },
        }
    }
}
