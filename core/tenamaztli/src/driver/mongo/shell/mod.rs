//! Los comandos de `mongosh` más comunes, como `db.pedidos.find({…})`. Se
//! interpretan aquí en lugar de incrustar un motor de JavaScript, que ocuparía
//! más memoria que el resto de la app.

mod arguments;
mod command;
mod lexer;
mod syntax;
mod value;

use mongodb::bson::{Bson, Document};

use self::command::Command;
pub use self::command::{Action, Find, Read, Update, Write};
use self::lexer::{TokenKind, lex_code};
pub use self::syntax::{highlight_mongo, mongo_mentions_credentials, mongo_risk, split_mongo};
use self::value::Parser;
use super::invalid_query;
use crate::error::Result;

/// Lo que se pidió en el editor. Sin colección propia, va sobre la elegida.
pub struct Request {
    pub collection: Option<String>,
    pub action: Action,
}

pub fn parse_request(text: &str) -> Result<Request> {
    if is_command(text) {
        let Command { collection, action } = Command::parse(text)?;
        return Ok(Request {
            collection: Some(collection),
            action,
        });
    }
    let find = Find {
        filter: parse_editor_filter(text)?,
        ..Default::default()
    };
    Ok(Request {
        collection: None,
        action: Action::Read(Read::Find(Box::new(find))),
    })
}

fn is_command(text: &str) -> bool {
    lex_code(text)
        .first()
        .is_some_and(|token| token.kind == TokenKind::Word && token.text == "db")
}

/// El JSON estricto manda. Si no lo es, se acepta la sintaxis de la consola, con
/// claves sin comillas y comentarios.
fn parse_editor_filter(text: &str) -> Result<Document> {
    if let Ok(filter) = super::parse_filter(text) {
        return Ok(filter);
    }
    let mut parser = Parser::new(text);
    if parser.is_at_end() {
        return Ok(Document::new());
    }
    if !parser.is_at("{") {
        return Err(invalid_query(
            "escribe un filtro como {\"campo\": 1} o un comando como db.coleccion.find({})",
        ));
    }
    let value = parser.value()?;
    parser.expect_end()?;
    match value {
        Bson::Document(filter) => Ok(filter),
        _ => Err(invalid_query("el filtro debe ser un objeto")),
    }
}
