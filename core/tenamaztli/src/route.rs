use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};

use crate::config::{ConnectionConfig, Engine, SshTunnel};
use crate::error::{ConnectionError, Result};

const SSH_PROGRAM: &str = "/usr/bin/ssh";
/// Más que una conexión directa: incluye el saludo SSH y su autenticación.
const TUNNEL_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_INTERVAL: Duration = Duration::from_millis(50);
const MAX_ERROR_BYTES: u64 = 4_096;

/// Dirección a la que se conecta el driver: la del servidor o la entrada local
/// de un túnel, que se cierra al soltar la ruta.
pub struct Route {
    pub host: String,
    pub port: u16,
    tunnel: Option<Child>,
}

impl Route {
    pub async fn open(config: &ConnectionConfig) -> Result<Self> {
        let Some(ssh) = &config.ssh else {
            return Ok(Self {
                host: config.host.clone(),
                port: config.port,
                tunnel: None,
            });
        };
        validate(ssh, config)?;
        let port = free_local_port()?;
        let mut child = spawn(ssh, config, port)?;
        timeout(TUNNEL_TIMEOUT, wait_until_ready(&mut child, port))
            .await
            .map_err(|_| ConnectionError::Tunnel {
                detail: format!("{} no respondió a tiempo", ssh.host),
            })??;
        Ok(Self {
            host: Ipv4Addr::LOCALHOST.to_string(),
            port,
            tunnel: Some(child),
        })
    }

    pub fn is_tunneled(&self) -> bool {
        self.tunnel.is_some()
    }
}

/// Un host que empieza con guion se interpretaría como una opción de `ssh`.
fn validate(ssh: &SshTunnel, config: &ConnectionConfig) -> Result<()> {
    let is_option = |text: &str| text.is_empty() || text.starts_with('-');
    if is_option(&ssh.host) || ssh.username.as_deref().is_some_and(is_option) {
        return Err(ConnectionError::InvalidConfig {
            detail: "el host o el usuario de SSH no es válido".into(),
        });
    }
    if config.use_tls && !matches!(config.engine, Engine::MySql | Engine::Postgres) {
        return Err(ConnectionError::InvalidConfig {
            detail: "TLS dentro de un túnel SSH solo está disponible en MySQL y PostgreSQL".into(),
        });
    }
    Ok(())
}

fn free_local_port() -> Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(tunnel_error)?;
    Ok(listener.local_addr().map_err(tunnel_error)?.port())
}

/// Usa el `ssh` del sistema para heredar su agente, su `config` y sus
/// `known_hosts`. Sin terminal no puede pedir contraseñas, de ahí `BatchMode`.
fn spawn(ssh: &SshTunnel, config: &ConnectionConfig, local_port: u16) -> Result<Child> {
    let remote = &config.host;
    let forward = format!("127.0.0.1:{local_port}:[{remote}]:{}", config.port);
    let mut command = Command::new(SSH_PROGRAM);
    command.args(["-N", "-T", "-L", &forward]);
    for option in [
        "BatchMode=yes",
        "ExitOnForwardFailure=yes",
        "ConnectTimeout=5",
        "ServerAliveInterval=15",
        "ServerAliveCountMax=2",
        // Compartir una conexión maestra dejaría el túnel abierto al cerrar.
        "ControlMaster=no",
        "ControlPath=none",
    ] {
        command.args(["-o", option]);
    }
    if let Some(port) = ssh.port {
        command.args(["-p", &port.to_string()]);
    }
    if let Some(username) = &ssh.username {
        command.args(["-l", username]);
    }
    if let Some(key) = &ssh.key_path {
        command.arg("-i").arg(Path::new(key));
    }
    command
        .args(["--", &ssh.host])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(tunnel_error)
}

async fn wait_until_ready(child: &mut Child, port: u16) -> Result<()> {
    let stderr = child.stderr.take();
    loop {
        if child.try_wait().map_err(tunnel_error)?.is_some() {
            return Err(ConnectionError::Tunnel {
                detail: read_reason(stderr).await,
            });
        }
        if TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_ok()
        {
            drain(stderr);
            return Ok(());
        }
        sleep(RETRY_INTERVAL).await;
    }
}

async fn read_reason(stderr: Option<impl AsyncRead + Unpin>) -> String {
    let mut reason = Vec::new();
    if let Some(stderr) = stderr {
        // Si la lectura falla, basta con lo que haya llegado.
        let _ = stderr.take(MAX_ERROR_BYTES).read_to_end(&mut reason).await;
    }
    let reason = String::from_utf8_lossy(&reason).trim().to_owned();
    if reason.is_empty() {
        "ssh terminó sin dar un motivo".into()
    } else {
        reason
    }
}

/// Sin nadie que lea, `ssh` se bloquearía al llenar la tubería de errores.
fn drain(stderr: Option<impl AsyncRead + Unpin + Send + 'static>) {
    if let Some(mut stderr) = stderr {
        tokio::spawn(async move { tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await });
    }
}

fn tunnel_error(error: std::io::Error) -> ConnectionError {
    ConnectionError::Tunnel {
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunneled(host: &str, engine: Engine, use_tls: bool) -> ConnectionConfig {
        ConnectionConfig {
            engine,
            use_tls,
            ssh: Some(SshTunnel {
                host: host.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn rejects_tunnels_that_could_not_work_or_inject_options() {
        for config in [
            tunneled("-oProxyCommand=true", Engine::MySql, false),
            tunneled("", Engine::MySql, false),
            tunneled("bastion", Engine::Redis, true),
        ] {
            let outcome = Route::open(&config).await.map(|route| route.port);
            assert!(matches!(
                outcome,
                Err(ConnectionError::InvalidConfig { .. })
            ));
        }
    }
}
