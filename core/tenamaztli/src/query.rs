use crate::sql::EditableTable;

/// Qué espera la app de la transacción. Lo decide el núcleo al ejecutar, porque
/// lo que recuerda la interfaz puede haber vencido.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Enum)]
pub enum TransactionMode {
    /// Usa la que haya, o ninguna.
    #[default]
    Current,
    /// Falla con `TransactionLost` si ya no está abierta.
    Required,
    /// Abre una si no la hay.
    Ensure,
}

#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct QueryRequest {
    /// Identifica la ejecución para poder cancelarla.
    pub id: String,
    /// SQL en `MySQL` y `PostgreSQL`, filtro o comando en `MongoDB` y patrón de keys en Redis.
    pub text: String,
    /// Base de datos en `MySQL` y `PostgreSQL`, o `base.colección` en `MongoDB`.
    pub target: Option<String>,
    /// `next_cursor` de la página anterior, o nada para la primera.
    pub cursor: Option<String>,
    pub transaction: TransactionMode,
    pub refinement: Refinement,
}

/// Filtros y orden elegidos en la tabla, que se suman a lo escrito.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct Refinement {
    pub filters: Vec<CellFilter>,
    pub sort: Option<ColumnSort>,
}

impl Refinement {
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty() && self.sort.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CellFilter {
    pub column: String,
    pub operator: FilterOperator,
    /// Sin valor, compara con `NULL`.
    pub value: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FilterOperator {
    Equals,
    Differs,
    Contains,
    AtLeast,
    AtMost,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ColumnSort {
    pub column: String,
    pub is_descending: bool,
}

/// Documento o key que se crea en `MongoDB` o Redis.
#[derive(Debug, Clone, uniffi::Record)]
pub struct InsertRequest {
    pub id: String,
    pub target: Option<String>,
    pub text: String,
}

/// Documentos o keys que se borran en `MongoDB` o Redis.
#[derive(Debug, Clone, uniffi::Record)]
pub struct DeleteRequest {
    pub id: String,
    pub target: Option<String>,
    pub row_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct QueryPage {
    pub columns: Vec<String>,
    /// Una celda sin valor es un `NULL` o un campo ausente.
    pub rows: Vec<Vec<Option<String>>>,
    pub next_cursor: Option<String>,
    /// Solo en sentencias que escriben.
    pub affected_rows: Option<u64>,
    /// Esta ejecución abrió una transacción que falta confirmar o deshacer.
    pub started_transaction: bool,
    /// Solo si todas las columnas salen de una misma tabla.
    pub editable: Option<EditableTable>,
    /// En `MongoDB` y Redis, lo que identifica a cada fila para editarla.
    pub row_ids: Vec<String>,
    /// En `MongoDB`, la `base.colección` de los documentos: un comando puede leer
    /// otra que la elegida. Sin ella no se pueden editar.
    #[uniffi(default = None)]
    pub source: Option<String>,
    /// Qué hizo un comando de `MongoDB` que escribe.
    #[uniffi(default = None)]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DocumentFormat {
    Json,
    PlainText,
}

/// Una fila completa, sin recortes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RowDocument {
    pub text: String,
    pub format: DocumentFormat,
    /// Falso si el texto no representa todo el contenido, como en una colección
    /// enorme o con datos binarios.
    pub is_editable: bool,
}

/// Celdas que cambian en una fila de `MongoDB` o Redis.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RowChange {
    pub id: String,
    pub target: Option<String>,
    pub row_id: String,
    pub cells: Vec<CellChange>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CellChange {
    pub column: String,
    /// Lo que mostraba la tabla. Si ya no coincide, alguien más la cambió.
    pub previous: Option<String>,
    pub value: Option<String>,
}

/// Un `RowDocument` de `MongoDB` o Redis después de editarlo.
#[derive(Debug, Clone, uniffi::Record)]
pub struct DocumentChange {
    pub id: String,
    pub target: Option<String>,
    pub row_id: String,
    pub original: String,
    pub edited: String,
}

/// Keys de Redis que se van a borrar juntas.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PurgeRequest {
    pub id: String,
    /// Sin patrón, vacía la base de la conexión.
    pub pattern: Option<String>,
}

/// Fila de una página que se quiere ver completa, sin recortes.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RowRequest {
    /// La consulta y el cursor de la página donde está.
    pub query: QueryRequest,
    /// Posición dentro de esa página.
    pub index: u32,
    pub columns: Vec<String>,
    /// Lo que muestra la tabla. Si al volver a leerla no coincide, los datos
    /// cambiaron y se trata de otra fila.
    pub cells: Vec<Option<String>>,
    /// El de `QueryPage::row_ids`; vacío en SQL.
    pub row_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ExportSummary {
    pub rows: u64,
    /// El resultado tenía más filas que el límite de exportación.
    pub is_truncated: bool,
}
