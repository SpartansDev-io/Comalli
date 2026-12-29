use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Engine {
    MySql,
    MongoDb,
    Redis,
}

#[derive(Clone, uniffi::Record)]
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
            engine: Engine::MySql,
            host: "localhost".into(),
            port: 3306,
            username: Some("ana".into()),
            password: Some("s3cr3ta".into()),
            database: None,
            use_tls: false,
            read_only: false,
        };

        let output = format!("{config:?}");

        assert!(!output.contains("s3cr3ta"));
        assert!(output.contains("[oculta]"));
    }
}
