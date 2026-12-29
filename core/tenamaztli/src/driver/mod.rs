mod cell;
mod mongo;
mod mysql;
mod postgres;
mod redis;
mod slot;
mod transaction;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use crate::config::{ConnectionConfig, Engine};
use crate::error::{ConnectionError, Result};
use crate::query::{
    DeleteRequest, DocumentChange, DocumentFormat, ExportSummary, InsertRequest, PurgeRequest,
    QueryPage, QueryRequest, RowChange, RowDocument, RowRequest,
};
use crate::route::Route;
use crate::schema::TableInfo;
use crate::structure::{AlterRequest, DatabaseObject, TablePath, TableStructure};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Los sockets se abren solo si hay operaciones simultáneas que los necesiten.
pub const MAX_CONNECTIONS_PER_SERVER: usize = 5;
pub const QUERY_TIMEOUT: Duration = Duration::from_secs(30);
pub const EXPORT_LIMIT: usize = 100_000;
/// Menor que `IDLE_TIMEOUT`, para que la conexión no se cierre a la mitad.
pub const EXPORT_TIMEOUT: Duration = Duration::from_mins(4);
pub const PAGE_SIZE: usize = 200;
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Contrato común de los motores. Crear un driver no abre sockets: eso ocurre
/// en `connect`. Entre todos sus sockets no puede pasar de
/// `MAX_CONNECTIONS_PER_SERVER`.
#[async_trait]
pub trait DatabaseDriver: Send + Sync {
    async fn connect(&self) -> Result<()>;
    async fn ping(&self) -> Result<()>;
    async fn server_version(&self) -> Result<String>;
    /// Bases de datos o colecciones sobre las que se puede consultar.
    async fn list_targets(&self) -> Result<Vec<String>>;
    /// Tablas y columnas de `target`, para el autocompletado y el árbol.
    async fn describe(&self, target: Option<String>) -> Result<Vec<TableInfo>>;
    /// Soltar el futuro cancela la consulta también en el servidor.
    async fn query(&self, request: QueryRequest) -> Result<QueryPage>;
    async fn full_row(&self, request: RowRequest) -> Result<RowDocument>;
    /// En SQL los cambios son sentencias, así que estas cuatro no se usan.
    async fn save_cells(&self, _change: RowChange) -> Result<()> {
        Err(unsupported())
    }
    async fn save_document(&self, _change: DocumentChange) -> Result<()> {
        Err(unsupported())
    }
    async fn insert(&self, _request: InsertRequest) -> Result<()> {
        Err(unsupported())
    }
    async fn delete(&self, _request: DeleteRequest) -> Result<()> {
        Err(unsupported())
    }
    /// Keys que hay en la base de Redis de la conexión.
    async fn count_keys(&self) -> Result<u64> {
        Err(unsupported())
    }
    /// Devuelve cuántas keys borró.
    async fn purge(&self, _request: PurgeRequest) -> Result<u64> {
        Err(unsupported())
    }
    async fn structure(&self, _table: TablePath) -> Result<TableStructure> {
        Err(unsupported())
    }
    /// Vistas, procedimientos, funciones, triggers y eventos.
    async fn objects(&self, _target: Option<String>) -> Result<Vec<DatabaseObject>> {
        Ok(Vec::new())
    }
    async fn definition(&self, _target: Option<String>, _object: DatabaseObject) -> Result<String> {
        Err(unsupported())
    }
    async fn alter(&self, _request: AlterRequest) -> Result<()> {
        Err(unsupported())
    }
    /// Escribe el resultado completo, hasta `EXPORT_LIMIT` filas.
    async fn export(
        &self,
        request: QueryRequest,
        columns: Vec<String>,
        path: PathBuf,
    ) -> Result<ExportSummary>;
    /// Solo `MySQL` y `PostgreSQL` las admiten.
    async fn has_open_transaction(&self) -> bool {
        false
    }
    /// Falla con `TransactionLost` si ya se había deshecho, por ejemplo por
    /// inactividad.
    async fn end_transaction(&self, _commit: bool) -> Result<()> {
        Err(ConnectionError::TransactionLost)
    }
    async fn disconnect(&self);
}

pub use mongo::{
    collection_index_command, highlight_mongo, mongo_mentions_credentials, mongo_risk,
    mongo_uri_config, split_mongo,
};

pub fn create_driver(config: ConnectionConfig, route: Route) -> Arc<dyn DatabaseDriver> {
    match config.engine {
        Engine::MySql => Arc::new(mysql::MySqlDriver::new(config, route)),
        Engine::Postgres => Arc::new(postgres::PostgresDriver::new(config, route)),
        Engine::MongoDb => Arc::new(mongo::MongoDriver::new(config, route)),
        Engine::Redis => Arc::new(redis::RedisDriver::new(config, route)),
    }
}

/// Posición desde la que continúa una página, para los motores que paginan por
/// desplazamiento.
fn parse_offset(cursor: Option<&str>) -> Result<usize> {
    cursor.map_or(Ok(0), |text| {
        text.parse().map_err(|_| ConnectionError::InvalidQuery {
            detail: "cursor de página inválido".into(),
        })
    })
}

fn unsupported() -> ConnectionError {
    ConnectionError::InvalidQuery {
        detail: "este motor no admite esa operación".into(),
    }
}

fn json_document(text: String) -> RowDocument {
    RowDocument {
        text,
        format: DocumentFormat::Json,
        is_editable: true,
    }
}

/// Los motores piden una fila de más; si llegó, hay otra página.
fn next_offset(offset: usize, fetched: usize) -> Option<String> {
    (fetched > PAGE_SIZE).then(|| (offset + PAGE_SIZE).to_string())
}
