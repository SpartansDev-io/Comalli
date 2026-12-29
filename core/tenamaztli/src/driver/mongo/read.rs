use std::time::Duration;

use mongodb::Cursor;
use mongodb::bson::{Document, doc};

use super::refine::{refine_filter, sort_document};
use super::shell::{Action, Find, Read};
use super::{MongoDriver, not_a_read, resolve, split_target, tabulate};
use crate::driver::{PAGE_SIZE, QUERY_TIMEOUT, next_offset};
use crate::error::{ConnectionError, Result};
use crate::query::{QueryPage, QueryRequest, Refinement};

impl MongoDriver {
    pub async fn page(
        &self,
        target: String,
        read: Read,
        refinement: &Refinement,
        offset: usize,
    ) -> Result<QueryPage> {
        // Los documentos de un `aggregate` no son los de la colección, aunque
        // conserven su `_id`.
        let is_from_collection = matches!(read, Read::Find(_));
        let mut cursor = self
            .open(
                &target,
                read.refined(refinement),
                offset,
                PAGE_SIZE + 1,
                QUERY_TIMEOUT,
            )
            .await?;
        let mut documents = Vec::new();
        while cursor.advance().await? {
            documents.push(cursor.deserialize_current()?);
        }
        let next_cursor = next_offset(offset, documents.len());
        documents.truncate(PAGE_SIZE);
        let page = tabulate(documents, next_cursor);
        Ok(if is_from_collection {
            QueryPage {
                source: Some(target),
                ..page
            }
        } else {
            QueryPage {
                row_ids: Vec::new(),
                ..page
            }
        })
    }

    /// Hasta `count` documentos a partir de `offset`.
    pub async fn open(
        &self,
        target: &str,
        read: Read,
        offset: usize,
        count: usize,
        time: Duration,
    ) -> Result<Cursor<Document>> {
        let (database, collection) = split_target(Some(target))?;
        let collection = self
            .client
            .get()?
            .database(database)
            .collection::<Document>(collection);
        match read {
            Read::Aggregate(mut pipeline) => {
                if offset > 0 {
                    pipeline.push(doc! { "$skip": offset as i64 });
                }
                pipeline.push(doc! { "$limit": count as i64 });
                Ok(collection.aggregate(pipeline).max_time(time).await?)
            }
            Read::Find(find) => {
                let remaining = find
                    .limit
                    .map_or(u64::MAX, |limit| limit.saturating_sub(offset as u64));
                let count = remaining.min(count as u64);
                // Para el servidor, cero sería no tener límite.
                if count == 0 {
                    return Err(ConnectionError::RowChanged);
                }
                let mut action = collection
                    .find(find.filter)
                    .skip(find.skip.saturating_add(offset as u64))
                    .limit(i64::try_from(count).unwrap_or(i64::MAX))
                    .max_time(time);
                if let Some(sort) = find.sort {
                    action = action.sort(sort);
                }
                if let Some(projection) = find.projection {
                    action = action.projection(projection);
                }
                Ok(action.await?)
            }
        }
    }
}

impl Read {
    /// Falso si a lo leído le faltan campos: guardarlo completo los borraría.
    pub fn returns_whole_documents(&self) -> bool {
        matches!(self, Self::Find(find) if find.projection.is_none())
    }

    /// Los filtros y el orden de la tabla van sobre el resultado: con un límite o
    /// un salto propios no se pueden mezclar con el filtro escrito.
    pub fn refined(self, refinement: &Refinement) -> Self {
        if refinement.is_empty() {
            return self;
        }
        match self {
            Self::Find(find) if find.skip == 0 && find.limit.is_none() => {
                Self::Find(Box::new(Find {
                    filter: refine_filter(find.filter, &refinement.filters),
                    sort: refinement.sort.as_ref().map(sort_document).or(find.sort),
                    ..*find
                }))
            }
            Self::Find(find) => Self::Aggregate(refined_pipeline(find.into_pipeline(), refinement)),
            Self::Aggregate(pipeline) => Self::Aggregate(refined_pipeline(pipeline, refinement)),
        }
    }
}

impl Find {
    fn into_pipeline(self) -> Vec<Document> {
        let skip = i64::try_from(self.skip).unwrap_or(i64::MAX);
        let limit = self
            .limit
            .map(|limit| i64::try_from(limit).unwrap_or(i64::MAX));
        let stages = [
            Some(doc! { "$match": self.filter }),
            self.sort.map(|sort| doc! { "$sort": sort }),
            Some(doc! { "$skip": skip }),
            limit.map(|limit| doc! { "$limit": limit }),
            self.projection
                .filter(|projection| !projection.is_empty())
                .map(|projection| doc! { "$project": projection }),
        ];
        stages.into_iter().flatten().collect()
    }
}

fn refined_pipeline(mut pipeline: Vec<Document>, refinement: &Refinement) -> Vec<Document> {
    if !refinement.filters.is_empty() {
        let filter = refine_filter(Document::new(), &refinement.filters);
        pipeline.push(doc! { "$match": filter });
    }
    if let Some(sort) = &refinement.sort {
        pipeline.push(doc! { "$sort": sort_document(sort) });
    }
    pipeline
}

/// Para volver a leer un resultado, algo que nunca debe repetir una escritura.
pub fn parse_read(request: &QueryRequest) -> Result<(String, Read)> {
    match resolve(request)? {
        (target, Action::Read(read)) => Ok((target, read)),
        (_, Action::Write(_)) => Err(not_a_read()),
    }
}
