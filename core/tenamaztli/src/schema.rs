#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TableInfo {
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
                    indexes: Vec::new(),
                }),
            }
        }
        tables
    }

    /// Reparte columnas indexadas que ya vienen ordenadas por índice.
    pub fn add_indexes(tables: &mut [Self], entries: Vec<(String, IndexInfo)>) {
        for (table, entry) in entries {
            let Some(table) = tables.iter_mut().find(|candidate| candidate.name == table) else {
                continue;
            };
            match table.indexes.last_mut() {
                Some(last) if last.name == entry.name => last.columns.extend(entry.columns),
                _ => table.indexes.push(entry),
            }
        }
    }
}
