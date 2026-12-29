use std::fmt;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Engine {
    #[default]
    MySql,
    Postgres,
    MongoDb,
    Redis,
}

/// Servidor intermedio. La autenticación usa el agente o una clave sin frase.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct SshTunnel {
    pub host: String,
    /// Sin valor, decide la configuración de `ssh`.
    pub port: Option<u16>,
    pub username: Option<String>,
    pub key_path: Option<String>,
}

#[derive(Clone, Default, uniffi::Record)]
pub struct ConnectionConfig {
    pub engine: Engine,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    /// Base de datos inicial. En `MongoDB` es la base de autenticación y en
    /// Redis el índice numérico.
    pub database: Option<String>,
    pub use_tls: bool,
    /// Archivo PEM de una autoridad propia, además de las públicas en `MySQL` y
    /// `PostgreSQL`.
    pub ca_path: Option<String>,
    pub ssh: Option<SshTunnel>,
    /// Hace que el núcleo rechace cualquier escritura.
    pub read_only: bool,
}

// Manual para que la contraseña no llegue nunca a un log.
impl fmt::Debug for ConnectionConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConnectionConfig")
            .field("engine", &self.engine)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[oculta]"))
            .field("database", &self.database)
            .field("use_tls", &self.use_tls)
            .field("ca_path", &self.ca_path)
            .field("ssh", &self.ssh)
            .field("read_only", &self.read_only)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_the_password() {
        let config = ConnectionConfig {
            username: Some("ana".into()),
            password: Some("s3cr3ta".into()),
            ..Default::default()
        };

        let output = format!("{config:?}");

        assert!(!output.contains("s3cr3ta"));
        assert!(output.contains("[oculta]"));
    }
}
