use std::path::PathBuf;
use std::sync::Arc;

use crate::config::ConnectionConfig;
use crate::driver::create_driver;
use crate::error::Result;
use crate::query::{
    DeleteRequest, DocumentChange, ExportSummary, InsertRequest, PurgeRequest, QueryPage,
    QueryRequest, RowChange, RowDocument, RowRequest,
};
use crate::route::Route;
use crate::schema::TableInfo;
use crate::session::{ServerInfo, SessionRegistry, disconnect, handshake};
use crate::structure::{AlterRequest, DatabaseObject, TablePath, TableStructure};

/// Avisa a la app de los cierres que ella no pidió.
#[uniffi::export(with_foreign)]
pub trait ConnectionObserver: Send + Sync {
    fn connection_closed_by_inactivity(&self, id: String);
}

/// Punto de entrada de la app. Crearlo no abre ninguna conexión.
#[derive(uniffi::Object)]
pub struct ConnectionManager {
    registry: Arc<SessionRegistry>,
}

#[uniffi::export(async_runtime = "tokio")]
impl ConnectionManager {
    #[uniffi::constructor]
    pub fn new(observer: Arc<dyn ConnectionObserver>) -> Self {
        let on_idle_close = Box::new(move |id| observer.connection_closed_by_inactivity(id));
        Self {
            registry: SessionRegistry::new(on_idle_close),
        }
    }

    /// Abre la conexión `id`, o la reemplaza si ya estaba abierta.
    pub async fn connect(&self, id: String, config: ConnectionConfig) -> Result<ServerInfo> {
        let route = Route::open(&config).await?;
        self.registry.open(id, create_driver(config, route)).await
    }

    /// Devuelve la latencia en milisegundos. Si el servidor ya no responde,
    /// cierra la conexión.
    pub async fn ping(&self, id: String) -> Result<f64> {
        self.registry.ping(&id).await
    }

    pub async fn list_targets(&self, id: String) -> Result<Vec<String>> {
        self.registry.list_targets(&id).await
    }

    pub async fn describe(&self, id: String, target: Option<String>) -> Result<Vec<TableInfo>> {
        self.registry.describe(&id, target).await
    }

    /// `query_id` es el `id` del `QueryRequest`. Si ya terminó, no hace nada.
    pub fn cancel_query(&self, query_id: String) {
        self.registry.cancel(&query_id);
    }

    pub async fn query(&self, id: String, request: QueryRequest) -> Result<QueryPage> {
        self.registry.query(&id, request).await
    }

    pub async fn full_row(&self, id: String, request: RowRequest) -> Result<RowDocument> {
        self.registry.full_row(&id, request).await
    }

    /// Guarda varias celdas de una fila a la vez, en `MongoDB` y Redis. Falla con
    /// `RowChanged` si alguien más las cambió.
    pub async fn save_cells(&self, id: String, change: RowChange) -> Result<()> {
        self.registry.save_cells(&id, change).await
    }

    /// Guarda un `RowDocument` editado, en `MongoDB` y Redis.
    pub async fn save_document(&self, id: String, change: DocumentChange) -> Result<()> {
        self.registry.save_document(&id, change).await
    }

    /// Crea un documento de `MongoDB` o una key de Redis.
    pub async fn insert(&self, id: String, request: InsertRequest) -> Result<()> {
        self.registry.insert(&id, request).await
    }

    /// Borra documentos de `MongoDB` o keys de Redis.
    pub async fn delete(&self, id: String, request: DeleteRequest) -> Result<()> {
        self.registry.delete(&id, request).await
    }

    /// Keys en la base de Redis de la conexión.
    pub async fn count_keys(&self, id: String) -> Result<u64> {
        self.registry.count_keys(&id).await
    }

    /// Borra todas las keys de la base de Redis, o las que sigan un patrón.
    /// Devuelve cuántas borró; si falla o se cancela, pudo borrar una parte.
    pub async fn purge(&self, id: String, request: PurgeRequest) -> Result<u64> {
        self.registry.purge(&id, request).await
    }

    /// Columnas, índices y llaves foráneas de una tabla o colección.
    pub async fn structure(&self, id: String, table: TablePath) -> Result<TableStructure> {
        self.registry.structure(&id, table).await
    }

    /// Vistas, procedimientos, funciones, triggers y eventos de una base.
    pub async fn objects(&self, id: String, target: Option<String>) -> Result<Vec<DatabaseObject>> {
        self.registry.objects(&id, target).await
    }

    /// El código que crea un objeto.
    pub async fn definition(
        &self,
        id: String,
        target: Option<String>,
        object: DatabaseObject,
    ) -> Result<String> {
        self.registry.definition(&id, target, object).await
    }

    /// Aplica cambios de estructura.
    pub async fn alter(&self, id: String, request: AlterRequest) -> Result<()> {
        self.registry.alter(&id, request).await
    }

    /// Exporta todo el resultado a un CSV, no solo la página visible. En
    /// `MongoDB` las columnas son las indicadas, porque cada documento puede
    /// tener otras.
    pub async fn export_csv(
        &self,
        id: String,
        request: QueryRequest,
        columns: Vec<String>,
        path: String,
    ) -> Result<ExportSummary> {
        let path = PathBuf::from(path);
        self.registry.export(&id, request, columns, path).await
    }

    /// Un error o el paso del tiempo también pueden cerrar la transacción.
    pub async fn has_open_transaction(&self, id: String) -> bool {
        self.registry.has_open_transaction(&id).await
    }

    /// Confirma o deshace la transacción abierta.
    pub async fn end_transaction(&self, id: String, commit: bool) -> Result<()> {
        self.registry.end_transaction(&id, commit).await
    }

    pub async fn disconnect(&self, id: String) {
        self.registry.close(&id).await;
    }

    /// Prueba una configuración sin guardarla ni dejar la conexión abierta.
    pub async fn test_connection(&self, config: ConnectionConfig) -> Result<ServerInfo> {
        let route = Route::open(&config).await?;
        let driver = create_driver(config, route);
        let info = handshake(driver.as_ref()).await?;
        disconnect(driver.as_ref()).await;
        Ok(info)
    }
}
