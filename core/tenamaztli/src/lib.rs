//! Núcleo de conexiones de Comalli para `MySQL`, `MongoDB` y Redis.

mod config;
mod driver;
mod error;
mod manager;
mod query;
mod session;

pub use config::{ConnectionConfig, Engine};
pub use error::ConnectionError;
pub use manager::{ConnectionManager, ConnectionObserver};
pub use query::{QueryPage, QueryRequest};
pub use session::ServerInfo;

uniffi::setup_scaffolding!();
