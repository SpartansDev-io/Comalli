//! Núcleo de conexiones de Comalli para `MySQL`, `PostgreSQL`, `MongoDB` y Redis.

mod config;
mod csv;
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
pub use query::{ExportSummary, QueryPage, QueryRequest, RowRequest, TransactionMode};
pub use schema::{ColumnInfo, IndexInfo, TableInfo};
pub use session::ServerInfo;
pub use sql::{
    CellEdit, CellValue, EditableColumn, EditableTable, SqlDialect, StatementRisk, SyntaxKind,
    TextSpan, update_cell_sql,
};

uniffi::setup_scaffolding!();
