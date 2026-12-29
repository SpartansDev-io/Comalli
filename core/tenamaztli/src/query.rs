use crate::sql::EditableTable;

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
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct QueryPage {
    pub columns: Vec<String>,
    /// Una celda sin valor es un `NULL` o un campo ausente.
    pub rows: Vec<Vec<Option<String>>>,
    pub next_cursor: Option<String>,
    /// Solo en sentencias que escriben.
    pub affected_rows: Option<u64>,
    /// Solo si todas las columnas salen de una misma tabla.
    pub editable: Option<EditableTable>,
}
