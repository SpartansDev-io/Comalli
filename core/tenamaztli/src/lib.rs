//! Núcleo de conexiones de Comalli para `MySQL`, `PostgreSQL`, `MongoDB` y Redis.

mod config;
mod copy;
mod csv;
mod driver;
mod error;
mod manager;
mod query;
mod route;
mod schema;
mod session;
mod sql;
mod structure;

pub use config::{ConnectionConfig, Engine, SshTunnel};
pub use copy::{CopyFormat, copy_rows};
pub use error::ConnectionError;
pub use manager::{ConnectionManager, ConnectionObserver};
pub use query::{
    CellChange, CellFilter, ColumnSort, DeleteRequest, DocumentChange, DocumentFormat,
    ExportSummary, FilterOperator, InsertRequest, PurgeRequest, QueryPage, QueryRequest,
    Refinement, RowChange, RowDocument, RowRequest, TransactionMode,
};
pub use schema::{ColumnInfo, ColumnReference, IndexInfo, TableInfo};
pub use session::ServerInfo;
pub use sql::{
    CellValue, EditableColumn, EditableTable, RowEdit, SqlDialect, StatementRisk, SyntaxKind,
    TextSpan, delete_row_sql, drop_object_sql, duplicate_row_json, insert_row_sql, lookup_sql,
    replace_object_sql, table_change_sql, update_row_sql,
};

pub use driver::{
    collection_index_command, highlight_mongo, mongo_mentions_credentials, mongo_risk,
    mongo_uri_config, split_mongo,
};
pub use structure::{
    AlterRequest, ColumnDefinition, DatabaseObject, ForeignKey, IndexDefinition, ObjectKind,
    TableChange, TablePath, TableStructure,
};

uniffi::setup_scaffolding!();
