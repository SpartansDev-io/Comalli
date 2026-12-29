use mongodb::bson::{Document, doc};

use super::{MongoDriver, parse_filter, split_target};
use crate::error::{ConnectionError, Result};
use crate::structure::{AlterRequest, IndexDefinition, TableStructure};

impl MongoDriver {
    pub async fn read_structure(&self, target: &str) -> Result<TableStructure> {
        let (database, collection) = split_target(Some(target))?;
        let indexes = self.indexes(database, collection).await?;
        Ok(TableStructure {
            indexes: indexes
                .into_iter()
                .map(|index| IndexDefinition {
                    is_primary: index.name == "_id_",
                    is_constraint: false,
                    name: index.name,
                    columns: index.columns,
                    is_unique: index.is_unique,
                })
                .collect(),
            ..Default::default()
        })
    }

    pub async fn run_alter(&self, request: &AlterRequest) -> Result<()> {
        if self.config.read_only {
            return Err(ConnectionError::ReadOnly);
        }
        let (database, _) = split_target(request.target.as_deref())?;
        let database = self.client.get()?.database(database);
        for statement in &request.statements {
            database.run_command(parse_filter(statement)?).await?;
        }
        Ok(())
    }
}

/// La orden que crea o borra un índice, tal como se muestra antes de aplicarla.
#[uniffi::export]
pub fn collection_index_command(
    collection: &str,
    index: &IndexDefinition,
    is_dropped: bool,
) -> String {
    let command = if is_dropped {
        doc! { "dropIndexes": collection, "index": &index.name }
    } else {
        let keys: Document = index
            .columns
            .iter()
            .map(|column| (column.clone(), 1.into()))
            .collect();
        let index = doc! { "key": keys, "name": &index.name, "unique": index.is_unique };
        doc! { "createIndexes": collection, "indexes": [index] }
    };
    super::edit::document_text(command)
}
