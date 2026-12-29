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
    /// SQL en `MySQL`, filtro JSON en `MongoDB` y patrón de keys en Redis.
    pub text: String,
    /// Base de datos en `MySQL` o `base.colección` en `MongoDB`.
    pub target: Option<String>,
    /// `next_cursor` de la página anterior, o nada para la primera.
    pub cursor: Option<String>,
    pub transaction: TransactionMode,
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
}
