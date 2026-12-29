//! Núcleo de conexiones de Comalli para `MySQL`, `MongoDB` y Redis.

mod config;
mod driver;
mod error;
mod manager;
mod query;
mod route;
mod schema;
mod session;
mod sql;

pub use config::{ConnectionConfig, Engine, SshTunnel};
pub use error::ConnectionError;
pub use manager::{ConnectionManager, ConnectionObserver};
pub use query::{QueryPage, QueryRequest, TransactionMode};
pub use schema::{ColumnInfo, TableInfo};
pub use session::ServerInfo;
pub use sql::{
    CellEdit, CellValue, EditableColumn, EditableTable, StatementRisk, SyntaxKind, TextSpan,
    update_cell_sql,
};

uniffi::setup_scaffolding!();
