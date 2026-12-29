use std::sync::{Arc, Mutex, PoisonError};

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs};
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_postgres::config::SslMode;
use tokio_postgres::{CancelToken, Client, Config};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::config::ConnectionConfig;
use crate::driver::{CONNECT_TIMEOUT, MAX_CONNECTIONS_PER_SERVER, QUERY_TIMEOUT};
use crate::error::{ConnectionError, Result};
use crate::route::Route;

/// La conexión que falta para el máximo queda reservada para cancelar.
const MAX_POOL_SIZE: usize = MAX_CONNECTIONS_PER_SERVER - 1;

struct Connection {
    database: String,
    client: Client,
    /// Termina cuando el socket se cierra.
    socket: JoinHandle<()>,
}

/// Conexión prestada. Soltarla sin `recycle` la cierra, y el servidor deshace lo
/// que tuviera pendiente.
pub struct Session {
    connection: Connection,
    _permit: OwnedSemaphorePermit,
}

impl Session {
    pub fn client(&self) -> &Client {
        &self.connection.client
    }

    pub fn database(&self) -> &str {
        &self.connection.database
    }
}

/// En `PostgreSQL` cada conexión pertenece a una sola base, así que las bases se
/// reparten el máximo: abrir otra cierra la que lleve más tiempo sin usarse.
pub struct DatabasePool {
    config: Config,
    tls: MakeRustlsConnect,
    permits: Arc<Semaphore>,
    /// De la más antigua a la más reciente.
    idle: Mutex<Vec<Connection>>,
}

impl DatabasePool {
    pub fn new(config: &ConnectionConfig, route: &Route) -> Result<Self> {
        Ok(Self {
            config: client_config(config, route),
            tls: tls_connector(config)?,
            permits: Arc::new(Semaphore::new(MAX_POOL_SIZE)),
            idle: Mutex::new(Vec::new()),
        })
    }

    pub async fn session(&self, database: &str) -> Result<Session> {
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|_| ConnectionError::NotConnected)?;
        let connection = if let Some(connection) = self.take_idle(database) {
            connection
        } else {
            self.close_surplus().await;
            self.open(database).await?
        };
        Ok(Session {
            connection,
            _permit: permit,
        })
    }

    pub fn recycle(&self, session: Session) {
        if !self.permits.is_closed() {
            self.with_idle(|idle| idle.push(session.connection));
        }
    }

    pub fn kill_switch(&self, session: &Session) -> KillSwitch {
        KillSwitch {
            target: Some((session.client().cancel_token(), self.tls.clone())),
        }
    }

    pub fn close(&self) {
        self.permits.close();
        self.with_idle(Vec::clear);
    }

    fn take_idle(&self, database: &str) -> Option<Connection> {
        self.with_idle(|idle| {
            idle.retain(|connection| !connection.client.is_closed());
            let index = idle
                .iter()
                .rposition(|connection| connection.database == database)?;
            Some(idle.remove(index))
        })
    }

    /// Espera a que el socket sobrante se cierre para no pasar del máximo.
    async fn close_surplus(&self) {
        let surplus = self.with_idle(|idle| {
            // Quien llama ya tiene su permiso, así que su lugar está descontado.
            let count = idle.len().saturating_sub(self.permits.available_permits());
            idle.drain(..count).collect::<Vec<_>>()
        });
        for connection in surplus {
            drop(connection.client);
            // Si el servidor no responde, el sistema cerrará el socket después.
            let _ = timeout(CONNECT_TIMEOUT, connection.socket).await;
        }
    }

    async fn open(&self, database: &str) -> Result<Connection> {
        let mut config = self.config.clone();
        config.dbname(database);
        let (client, driver) = config.connect(self.tls.clone()).await?;
        // Un fallo del socket llega también a quien esté esperando una respuesta.
        let socket = tokio::spawn(async move { drop(driver.await) });
        client.batch_execute(&session_setup()).await?;
        Ok(Connection {
            database: database.to_owned(),
            client,
            socket,
        })
    }

    fn with_idle<T>(&self, action: impl FnOnce(&mut Vec<Connection>) -> T) -> T {
        action(&mut self.idle.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Deja la sesión como recién abierta: una consulta pudo cambiar su rol o sus
/// ajustes.
pub fn session_reset() -> String {
    format!(
        "SET SESSION AUTHORIZATION DEFAULT; RESET ALL; UNLISTEN *; {}",
        session_setup()
    )
}

fn session_setup() -> String {
    time_limit_sql(QUERY_TIMEOUT)
}

pub fn time_limit_sql(limit: std::time::Duration) -> String {
    format!("SET statement_timeout = {}", limit.as_millis())
}

fn client_config(config: &ConnectionConfig, route: &Route) -> Config {
    let mut client = Config::new();
    client
        .port(route.port)
        .application_name("Comalli")
        .connect_timeout(CONNECT_TIMEOUT)
        .ssl_mode(if config.use_tls {
            SslMode::Require
        } else {
            SslMode::Disable
        });
    client.host(&config.host);
    if route.is_tunneled() {
        // El certificado lleva el nombre del servidor, no el del túnel.
        client.hostaddr(std::net::Ipv4Addr::LOCALHOST.into());
    }
    if let Some(username) = &config.username {
        client.user(username);
    }
    if let Some(password) = &config.password {
        client.password(password);
    }
    client
}

fn tls_connector(config: &ConnectionConfig) -> Result<MakeRustlsConnect> {
    let mut roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    if let Some(path) = &config.ca_path {
        let invalid = |detail: String| ConnectionError::InvalidConfig { detail };
        let certificates =
            CertificateDer::pem_file_iter(path).map_err(|error| invalid(error.to_string()))?;
        for certificate in certificates {
            let certificate = certificate.map_err(|error| invalid(error.to_string()))?;
            roots
                .add(certificate)
                .map_err(|error| invalid(error.to_string()))?;
        }
    }
    let client = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|error| ConnectionError::InvalidConfig {
            detail: error.to_string(),
        })?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(MakeRustlsConnect::new(client))
}

/// Detiene en el servidor una consulta abandonada, que de otro modo seguiría
/// corriendo hasta agotar su tiempo.
pub struct KillSwitch {
    target: Option<(CancelToken, MakeRustlsConnect)>,
}

impl KillSwitch {
    pub fn disarm(&mut self) {
        self.target = None;
    }
}

impl Drop for KillSwitch {
    fn drop(&mut self) {
        let Some((token, tls)) = self.target.take() else {
            return;
        };
        if let Ok(runtime) = Handle::try_current() {
            // Si falla no hay a quién avisar: la consulta termina por su límite.
            runtime.spawn(timeout(CONNECT_TIMEOUT, async move {
                drop(token.cancel_query(tls).await);
            }));
        }
    }
}
