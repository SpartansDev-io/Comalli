//! Cambios sobre un documento. Cada uno exige que lo que se editó siga igual en
//! el servidor, para no pisar lo que otro haya escrito mientras tanto.

use mongodb::bson::oid::ObjectId;
use mongodb::bson::{Bson, DateTime, Decimal128, Document, doc};

use super::{bson_cell, invalid_query};
use crate::error::{ConnectionError, Result};
use crate::query::CellChange;

const ID: &str = "_id";

pub fn row_id(document: &Document) -> String {
    document.get(ID).map_or_else(String::new, |id| {
        id.clone().into_canonical_extjson().to_string()
    })
}

pub fn parse_id(text: &str) -> Result<Bson> {
    parse_json(text).map_err(|_| invalid_query("el documento no tiene un _id que lo identifique"))
}

pub fn document_text(document: Document) -> String {
    format!("{:#}", Bson::Document(document).into_relaxed_extjson())
}

/// El filtro y la actualización que aplican varios cambios de una vez.
pub fn cell_update(document: &Document, changes: &[CellChange]) -> Result<(Document, Document)> {
    let mut filter = doc! { ID: document.get(ID) };
    let mut fields = Document::new();
    for change in changes {
        let name = change.column.as_str();
        if name == ID {
            return Err(invalid_query("el _id de un documento no se puede cambiar"));
        }
        if !is_plain_name(name) {
            return Err(invalid_query(format!(
                "edita «{name}» desde el documento completo"
            )));
        }
        let current = document.get(name);
        if current.cloned().map(bson_cell) != change.previous {
            return Err(ConnectionError::RowChanged);
        }
        filter.insert(name, unchanged(current));
        let value = match &change.value {
            Some(text) => parse_like(current, text)?,
            None => Bson::Null,
        };
        fields.insert(name, value);
    }
    Ok((filter, doc! { "$set": fields }))
}

/// El filtro y el documento que reemplaza a otro completo.
pub fn replacement(
    current: Document,
    original: &str,
    edited: &str,
) -> Result<(Document, Document)> {
    if document_text(current.clone()) != original {
        return Err(ConnectionError::RowChanged);
    }
    let mut filter = Document::new();
    for (name, value) in current.iter().filter(|(name, _)| is_plain_name(name)) {
        filter.insert(name, unchanged(Some(value)));
    }
    let edited = parse_json(edited)?;
    let Bson::Document(edited) = keep_types(&Bson::Document(current.clone()), edited) else {
        return Err(invalid_query("el documento debe ser un objeto JSON"));
    };
    if edited.get(ID) != current.get(ID) {
        return Err(invalid_query("el _id de un documento no se puede cambiar"));
    }
    Ok((filter, edited))
}

/// Un punto o un `$` en el nombre tienen un significado especial en un filtro.
fn is_plain_name(name: &str) -> bool {
    !name.contains('.') && !name.starts_with('$')
}

fn unchanged(value: Option<&Bson>) -> Document {
    match value {
        Some(value) => doc! { "$eq": value },
        None => doc! { "$exists": false },
    }
}

fn parse_json(text: &str) -> Result<Bson> {
    let json: serde_json::Value = serde_json::from_str(text).map_err(invalid_query)?;
    Bson::try_from(json).map_err(invalid_query)
}

/// En la celda se escribe sin comillas ni tipos: se conserva el que ya tenía.
fn parse_like(current: Option<&Bson>, text: &str) -> Result<Bson> {
    let expected = |kind: &str| invalid_query(format!("«{text}» no es {kind}"));
    match current {
        Some(Bson::String(_)) => Ok(text.into()),
        Some(Bson::Int32(_) | Bson::Int64(_)) => {
            let number: i64 = text.parse().map_err(|_| expected("un número entero"))?;
            let is_long = matches!(current, Some(Bson::Int64(_)));
            Ok(match i32::try_from(number) {
                Ok(short) if !is_long => Bson::Int32(short),
                _ => Bson::Int64(number),
            })
        }
        Some(Bson::Double(_)) => {
            let number = text.parse().map_err(|_| expected("un número"))?;
            Ok(Bson::Double(number))
        }
        Some(Bson::Decimal128(_)) => {
            let number: Decimal128 = text.parse().map_err(|_| expected("un número decimal"))?;
            Ok(Bson::Decimal128(number))
        }
        Some(Bson::Boolean(_)) => {
            let value = text.parse().map_err(|_| expected("true o false"))?;
            Ok(Bson::Boolean(value))
        }
        Some(Bson::DateTime(_)) => {
            let date = DateTime::parse_rfc3339_str(text)
                .map_err(|_| expected("una fecha como 2026-12-28T10:00:00Z"))?;
            Ok(Bson::DateTime(date))
        }
        Some(Bson::ObjectId(_)) => {
            let id = ObjectId::parse_str(text).map_err(|_| expected("un ObjectId"))?;
            Ok(Bson::ObjectId(id))
        }
        // Sin un tipo previo, `5` es un número y `hola`, un texto.
        None | Some(Bson::Null) => Ok(parse_json(text).unwrap_or_else(|_| text.into())),
        Some(current) => Ok(keep_types(current, parse_json(text)?)),
    }
}

/// El JSON no distingue los tipos numéricos: donde había un `Int64` o un
/// `Double`, el número editado sigue siéndolo.
fn keep_types(original: &Bson, edited: Bson) -> Bson {
    match (original, edited) {
        (Bson::Document(original), Bson::Document(edited)) => {
            let fields = edited.into_iter().map(|(name, value)| {
                let value = match original.get(&name) {
                    Some(previous) => keep_types(previous, value),
                    None => value,
                };
                (name, value)
            });
            Bson::Document(fields.collect())
        }
        (Bson::Array(original), Bson::Array(edited)) => {
            let previous = original.iter().map(Some).chain(std::iter::repeat(None));
            let items = edited.into_iter().zip(previous);
            Bson::Array(
                items
                    .map(|(value, previous)| match previous {
                        Some(previous) => keep_types(previous, value),
                        None => value,
                    })
                    .collect(),
            )
        }
        (Bson::Int64(_), Bson::Int32(number)) => Bson::Int64(number.into()),
        (Bson::Double(_), Bson::Int32(number)) => Bson::Double(number.into()),
        (_, edited) => edited,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(column: &str, previous: Option<&str>, value: Option<&str>) -> CellChange {
        CellChange {
            column: column.into(),
            previous: previous.map(str::to_owned),
            value: value.map(str::to_owned),
        }
    }

    fn sample() -> Document {
        doc! { "_id": 7, "total": 5_i64, "precio": 2.0, "nota": "a", "pagado": true, "a.b": 1 }
    }

    #[test]
    fn a_cell_keeps_the_type_of_its_field() {
        let (filter, update) = cell_update(
            &sample(),
            &[
                change("total", Some("5"), Some("6")),
                change("nota", Some("a"), Some("8")),
                change("pagado", Some("true"), None),
                change("nuevo", None, Some("[1]")),
            ],
        )
        .unwrap();

        assert_eq!(
            update,
            doc! { "$set": { "total": 6_i64, "nota": "8", "pagado": null, "nuevo": [1] } }
        );
        assert_eq!(
            filter.get_document("nuevo").unwrap(),
            &doc! { "$exists": false }
        );
        assert_eq!(
            filter.get_document("total").unwrap(),
            &doc! { "$eq": 5_i64 }
        );
    }

    #[test]
    fn rejects_values_of_another_type_and_stale_cells() {
        for invalid in [
            change("total", Some("5"), Some("1.5")),
            change("pagado", Some("true"), Some("sí")),
            change("_id", Some("7"), Some("8")),
            change("a.b", Some("1"), Some("2")),
        ] {
            let outcome = cell_update(&sample(), std::slice::from_ref(&invalid));
            assert!(
                matches!(outcome, Err(ConnectionError::InvalidQuery { .. })),
                "{invalid:?}"
            );
        }
        let stale = cell_update(&sample(), &[change("nota", Some("b"), Some("c"))]);
        assert_eq!(stale, Err(ConnectionError::RowChanged));
    }

    #[test]
    fn editing_the_document_keeps_numeric_types() {
        let current = sample();
        let original = document_text(current.clone());
        let edited = original.replace("5", "6").replace("2.0", "3");

        let (_, document) = replacement(current.clone(), &original, &edited).unwrap();
        assert_eq!(document.get("total"), Some(&Bson::Int64(6)));
        assert_eq!(document.get("precio"), Some(&Bson::Double(3.0)));

        let moved = original.replace("\"_id\": 7", "\"_id\": 8");
        assert!(replacement(current.clone(), &original, &moved).is_err());
        assert_eq!(
            replacement(current, "{}", &original),
            Err(ConnectionError::RowChanged)
        );
    }
}
