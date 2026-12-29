use mongodb::options::{AuthMechanism, ConnectionString, HostInfo, ServerAddress, Tls};

use crate::config::{ConnectionConfig, Engine};
use crate::error::{ConnectionError, Result};

const SRV_SCHEME: &str = "mongodb+srv://";
const DEFAULT_PORT: u16 = 27017;

/// Los datos de conexión de una URI `mongodb://`. Igual que en Mongoose, sin
/// `authSource` la base de la URI es también la de autenticación.
#[uniffi::export]
pub fn mongo_uri_config(uri: &str) -> Result<ConnectionConfig> {
    let uri = uri.trim();
    if uri.starts_with(SRV_SCHEME) {
        return Err(invalid(
            "las URIs mongodb+srv:// no están soportadas; usa una mongodb:// con un solo servidor.",
        ));
    }
    // El error del driver se descarta: podría citar partes de la URI.
    let parsed = ConnectionString::parse(uri).map_err(|_| {
        invalid(
            "la URI de MongoDB está mal escrita. Si el usuario o la contraseña llevan \
             @ : / ? # % van codificados; por ejemplo, @ es %40.",
        )
    })?;
    let (host, port) = single_host(parsed.host_info)?;
    let credential = parsed.credential.unwrap_or_default();
    require_password_mechanism(credential.mechanism.as_ref())?;
    let (use_tls, ca_path) = match parsed.tls {
        Some(Tls::Enabled(options)) => (true, options.ca_file_path),
        _ => (false, None),
    };
    Ok(ConnectionConfig {
        engine: Engine::MongoDb,
        host,
        port,
        username: credential.username,
        password: credential.password,
        database: credential.source.or(parsed.default_database),
        use_tls,
        ca_path: ca_path.map(|path| path.to_string_lossy().into_owned()),
        ..Default::default()
    })
}

fn single_host(info: HostInfo) -> Result<(String, u16)> {
    let HostInfo::HostIdentifiers(hosts) = info else {
        return Err(invalid("la URI debe indicar un servidor."));
    };
    match <[ServerAddress; 1]>::try_from(hosts) {
        Ok([ServerAddress::Tcp { host, port }]) => Ok((host, port.unwrap_or(DEFAULT_PORT))),
        Ok(_) => Err(invalid("la URI debe indicar un host, no un socket.")),
        Err(_) => Err(invalid(
            "la URI trae varios servidores y Comalli se conecta a uno solo. Deja el primario.",
        )),
    }
}

fn require_password_mechanism(mechanism: Option<&AuthMechanism>) -> Result<()> {
    match mechanism {
        None | Some(AuthMechanism::ScramSha1 | AuthMechanism::ScramSha256) => Ok(()),
        Some(_) => Err(invalid(
            "la URI pide un authMechanism no soportado; solo se admite usuario y contraseña.",
        )),
    }
}

fn invalid(detail: &str) -> ConnectionError {
    ConnectionError::InvalidConfig {
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_field_and_decodes_credentials() {
        let config = mongo_uri_config(
            " mongodb://ana:p%40ss%2Fw@db.example.com:27018/tienda?authSource=cuentas&tls=true\
             &tlsCAFile=/tmp/ca.pem&retryWrites=true\n",
        )
        .unwrap();

        assert_eq!(config.engine, Engine::MongoDb);
        assert_eq!(
            (config.host.as_str(), config.port),
            ("db.example.com", 27018)
        );
        assert_eq!(config.username.as_deref(), Some("ana"));
        assert_eq!(config.password.as_deref(), Some("p@ss/w"));
        assert_eq!(config.database.as_deref(), Some("cuentas"));
        assert!(config.use_tls);
        assert_eq!(config.ca_path.as_deref(), Some("/tmp/ca.pem"));
    }

    #[test]
    fn the_uri_database_authenticates_unless_auth_source_says_otherwise() {
        let database = |uri| mongo_uri_config(uri).unwrap().database;

        assert_eq!(
            database("mongodb://a:b@h/tienda").as_deref(),
            Some("tienda")
        );
        assert_eq!(
            database("mongodb://a:b@h/tienda?authSource=admin").as_deref(),
            Some("admin")
        );
        assert_eq!(database("mongodb://a:b@h"), None);
        assert_eq!(mongo_uri_config("mongodb://h").unwrap().port, DEFAULT_PORT);
    }

    #[test]
    fn rejects_what_it_cannot_connect_to_without_leaking_the_password() {
        for uri in [
            "mongodb+srv://ana:s3cr3ta@cluster.example.com/tienda",
            "mongodb://ana:s3cr3ta@uno,dos/tienda",
            "mongodb://ana:s3cr3ta@/tienda",
            "mongodb://ana:s3cr3ta/@h/tienda",
            "mongodb://ana:s3cr3ta@h/?authMechanism=PLAIN",
            "mongodb://ana:s3cr3ta@h/?connectTimeoutMS=s3cr3ta",
            "postgres://ana:s3cr3ta@h/tienda",
        ] {
            let error = mongo_uri_config(uri).unwrap_err();

            assert!(matches!(error, ConnectionError::InvalidConfig { .. }));
            assert!(!error.to_string().contains("s3cr3ta"), "{error}");
        }
    }
}
