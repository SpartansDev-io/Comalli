#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ConnectionError {
    #[error("el servidor no respondió en {seconds} s")]
    Timeout { seconds: u64 },
    #[error("no se pudo abrir el túnel SSH: {detail}")]
    Tunnel { detail: String },
    #[error("la transacción ya no está abierta")]
    TransactionLost,
    #[error("no se pudo escribir el archivo: {detail}")]
    File { detail: String },
    #[error("la fila cambió desde que se mostró")]
    RowChanged,
    #[error("consulta cancelada")]
    Cancelled,
    #[error("la conexión es de solo lectura")]
    ReadOnly,
    #[error("no hay una conexión activa")]
    NotConnected,
    #[error("credenciales rechazadas: {detail}")]
    Authentication { detail: String },
    #[error("servidor inaccesible: {detail}")]
    Unreachable { detail: String },
    #[error("configuración inválida: {detail}")]
    InvalidConfig { detail: String },
    #[error("consulta inválida: {detail}")]
    InvalidQuery { detail: String },
    #[error("error del servidor: {detail}")]
    Server { detail: String },
}

pub type Result<T> = std::result::Result<T, ConnectionError>;
