#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TableInfo {
    /// Solo en `PostgreSQL`, donde una base puede repetir nombres de tabla.
    pub schema: Option<String>,
    pub name: String,
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IndexInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub is_unique: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_primary_key: bool,
    pub is_nullable: bool,
}

#[derive(Debug)]
pub struct TableName {
    pub schema: Option<String>,
    pub name: String,
}

impl TableInfo {
    fn is(&self, table: &TableName) -> bool {
        self.name == table.name && self.schema == table.schema
    }

    /// Agrupa columnas que ya vienen ordenadas por tabla.
    pub fn group(columns: Vec<(TableName, ColumnInfo)>) -> Vec<Self> {
        let mut tables: Vec<Self> = Vec::new();
        for (table, column) in columns {
            match tables.last_mut() {
                Some(last) if last.is(&table) => last.columns.push(column),
                _ => tables.push(Self {
                    schema: table.schema,
                    name: table.name,
                    columns: vec![column],
                    indexes: Vec::new(),
                }),
            }
        }
        tables
    }

    /// Reparte columnas indexadas que ya vienen ordenadas por índice.
    pub fn add_indexes(tables: &mut [Self], entries: Vec<(TableName, IndexInfo)>) {
        for (table, entry) in entries {
            let Some(table) = tables.iter_mut().find(|candidate| candidate.is(&table)) else {
                continue;
            };
            match table.indexes.last_mut() {
                Some(last) if last.name == entry.name => last.columns.extend(entry.columns),
                _ => table.indexes.push(entry),
            }
        }
    }
}
