use mongodb::bson::{Bson, Document};
use mongodb::options::UpdateModifications;

use super::super::invalid_query;
use crate::error::Result;

/// Los argumentos de un método, que se piden en orden.
pub struct Arguments {
    method: &'static str,
    values: std::vec::IntoIter<Bson>,
}

impl Arguments {
    pub fn new(method: &'static str, values: Vec<Bson>) -> Self {
        Self {
            method,
            values: values.into_iter(),
        }
    }

    pub fn document(&mut self, name: &str) -> Result<Document> {
        self.optional_document(name)?
            .ok_or_else(|| self.expected(name, "un objeto"))
    }

    pub fn optional_document(&mut self, name: &str) -> Result<Option<Document>> {
        match self.values.next() {
            None => Ok(None),
            Some(Bson::Document(document)) => Ok(Some(document)),
            Some(_) => Err(self.expected(name, "un objeto")),
        }
    }

    pub fn documents(&mut self, name: &str) -> Result<Vec<Document>> {
        let documents = self.values.next().and_then(into_documents);
        documents.ok_or_else(|| self.expected(name, "una lista de objetos"))
    }

    /// Un cambio con operadores o un pipeline. Un documento sin operadores
    /// reemplazaría al que ya existe.
    pub fn update(&mut self) -> Result<UpdateModifications> {
        match self.values.next() {
            Some(Bson::Document(update)) => {
                let has_operators =
                    !update.is_empty() && update.keys().all(|key| key.starts_with('$'));
                has_operators
                    .then_some(UpdateModifications::Document(update))
                    .ok_or_else(|| self.expected("el cambio", "operadores, como {$set: {…}}"))
            }
            Some(pipeline @ Bson::Array(_)) => into_documents(pipeline)
                .filter(|stages| !stages.is_empty())
                .map(UpdateModifications::Pipeline)
                .ok_or_else(|| self.expected("el cambio", "una lista de etapas")),
            _ => Err(self.expected("el cambio", "un objeto")),
        }
    }

    pub fn count(&mut self) -> Result<u64> {
        let count = match self.values.next() {
            Some(Bson::Int32(count)) => u64::try_from(count).ok(),
            Some(Bson::Int64(count)) => u64::try_from(count).ok(),
            _ => None,
        };
        count.ok_or_else(|| self.expected("la cantidad", "un entero positivo"))
    }

    pub fn finish(mut self) -> Result<()> {
        if self.values.next().is_none() {
            return Ok(());
        }
        Err(invalid_query(format!(
            "{} tiene argumentos u opciones que Comalli no admite",
            self.method
        )))
    }

    fn expected(&self, name: &str, kind: &str) -> crate::error::ConnectionError {
        invalid_query(format!("en {}, {name} debe ser {kind}", self.method))
    }
}

pub fn into_documents(value: Bson) -> Option<Vec<Document>> {
    let Bson::Array(values) = value else {
        return None;
    };
    values
        .into_iter()
        .map(|value| match value {
            Bson::Document(document) => Some(document),
            _ => None,
        })
        .collect()
}
