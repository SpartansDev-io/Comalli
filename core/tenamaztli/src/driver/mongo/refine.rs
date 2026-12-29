//! Filtros y orden elegidos en la tabla, sobre todo el resultado.

use mongodb::bson::oid::ObjectId;
use mongodb::bson::{Bson, DateTime, Document, doc};

use crate::query::{CellFilter, ColumnSort, FilterOperator};

pub fn refine_filter(filter: Document, cells: &[CellFilter]) -> Document {
    if cells.is_empty() {
        return filter;
    }
    let mut conditions = vec![filter];
    conditions.extend(cells.iter().map(condition));
    doc! { "$and": conditions }
}

/// El `_id` desempata: sin él, una página podría repetir documentos de otra.
pub fn sort_document(sort: &ColumnSort) -> Document {
    let direction = if sort.is_descending { -1 } else { 1 };
    let mut order = doc! { &sort.column: direction };
    if sort.column != "_id" {
        order.insert("_id", 1);
    }
    order
}

fn condition(filter: &CellFilter) -> Document {
    let column = filter.column.as_str();
    let compare = |operator: &str| -> Vec<Document> {
        candidates(filter.value.as_deref())
            .into_iter()
            .map(|value| doc! { column: { operator: value } })
            .collect()
    };
    match filter.operator {
        FilterOperator::Equals => doc! { "$or": compare("$eq") },
        FilterOperator::Differs => doc! { "$nor": compare("$eq") },
        FilterOperator::AtLeast => doc! { "$or": compare("$gte") },
        FilterOperator::AtMost => doc! { "$or": compare("$lte") },
        FilterOperator::Contains => {
            let text = escape_pattern(filter.value.as_deref().unwrap_or_default());
            doc! { column: { "$regex": text, "$options": "i" } }
        }
    }
}

/// La celda no dice de qué tipo es su valor, y `5` no es igual a `"5"`: se buscan
/// todos los que se muestran con ese texto.
fn candidates(text: Option<&str>) -> Vec<Bson> {
    let Some(text) = text else {
        return vec![Bson::Null];
    };
    let mut values = vec![Bson::String(text.into())];
    let json = serde_json::from_str::<serde_json::Value>(text).ok();
    values.extend(json.and_then(|json| Bson::try_from(json).ok()));
    values.extend(ObjectId::parse_str(text).ok().map(Bson::ObjectId));
    values.extend(DateTime::parse_rfc3339_str(text).ok().map(Bson::DateTime));
    values
}

fn escape_pattern(text: &str) -> String {
    text.chars().fold(String::new(), |mut pattern, c| {
        if c.is_ascii_punctuation() {
            pattern.push('\\');
        }
        pattern.push(c);
        pattern
    })
}
