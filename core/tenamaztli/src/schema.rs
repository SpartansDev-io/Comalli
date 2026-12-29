#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TableInfo {
    pub name: String,
    pub columns: Vec<ColumnInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_primary_key: bool,
    pub is_nullable: bool,
}

impl TableInfo {
    /// Agrupa columnas que ya vienen ordenadas por tabla.
    pub fn group(columns: Vec<(String, ColumnInfo)>) -> Vec<Self> {
        let mut tables: Vec<Self> = Vec::new();
        for (table, column) in columns {
            match tables.last_mut() {
                Some(last) if last.name == table => last.columns.push(column),
                _ => tables.push(Self {
                    name: table,
                    columns: vec![column],
                }),
            }
        }
        tables
    }
}
