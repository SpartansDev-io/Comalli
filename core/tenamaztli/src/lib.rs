//! Núcleo de conexiones de Comalli para `MySQL`, `MongoDB` y Redis.

mod config;
mod driver;
mod error;
mod manager;
mod query;
mod schema;
mod session;
mod sql;

pub use config::{ConnectionConfig, Engine};
pub use error::ConnectionError;
pub use manager::{ConnectionManager, ConnectionObserver};
pub use query::{QueryPage, QueryRequest};
pub use schema::{ColumnInfo, TableInfo};
pub use session::ServerInfo;
pub use sql::{StatementRisk, SyntaxKind, TextSpan};

uniffi::setup_scaffolding!();
