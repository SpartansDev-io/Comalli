use mongodb::Collection;
use mongodb::bson::Document;
use mongodb::results::UpdateResult;

use super::shell::{Update, Write};
use super::{MongoDriver, split_target};
use crate::driver::QUERY_TIMEOUT;
use crate::error::Result;
use crate::query::QueryPage;

impl MongoDriver {
    pub async fn write(&self, target: &str, write: Write) -> Result<QueryPage> {
        let collection = self.writable_collection(Some(target))?;
        let (affected, outcome) = match write {
            Write::Insert(documents) => {
                let created = collection.insert_many(documents).await?.inserted_ids.len() as u64;
                (created, count(created, "creado"))
            }
            Write::Update(update) => describe(&run_update(&collection, *update).await?),
            Write::Delete { filter, is_many } => {
                let deletion = if is_many {
                    collection.delete_many(filter).await?
                } else {
                    collection.delete_one(filter).await?
                };
                let deleted = deletion.deleted_count;
                (deleted, count(deleted, "borrado"))
            }
            Write::Output(pipeline) => {
                let mut cursor = collection
                    .aggregate(pipeline)
                    .max_time(QUERY_TIMEOUT)
                    .await?;
                while cursor.advance().await? {}
                (0, "resultado guardado en la colección de destino".into())
            }
        };
        let (_, name) = split_target(Some(target))?;
        Ok(QueryPage {
            affected_rows: Some(affected),
            summary: Some(format!("{name}: {outcome}")),
            ..Default::default()
        })
    }
}

async fn run_update(collection: &Collection<Document>, update: Update) -> Result<UpdateResult> {
    let Update {
        filter,
        modifications,
        is_many,
        is_upsert,
        array_filters,
    } = update;
    let mut action = if is_many {
        collection.update_many(filter, modifications)
    } else {
        collection.update_one(filter, modifications)
    };
    if let Some(array_filters) = array_filters {
        action = action.array_filters(array_filters);
    }
    Ok(action.upsert(is_upsert).await?)
}

/// Distingue no encontrar nada de que ya tuviera esos valores.
fn describe(result: &UpdateResult) -> (u64, String) {
    if result.upserted_id.is_some() {
        return (1, count(1, "creado"));
    }
    let modified = result.modified_count;
    let outcome = match result.matched_count {
        0 => "ningún documento coincide con el filtro".into(),
        matched => format!(
            "{}, {}",
            count(matched, "encontrado"),
            count(modified, "modificado")
        ),
    };
    (modified, outcome)
}

fn count(amount: u64, participle: &str) -> String {
    let plural = if amount == 1 { "" } else { "s" };
    format!("{amount} {participle}{plural}")
}
