//! Lectura superficial de SQL: lo justo para clasificar, separar y colorear
//! sentencias sin un analizador completo.

mod lexer;
mod statement;
mod syntax;

pub use statement::{Statement, StatementKind};
pub use syntax::{StatementRisk, SyntaxKind, TextSpan};
