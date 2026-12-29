//! Lectura superficial de SQL: lo justo para clasificar, separar y colorear
//! sentencias sin un analizador completo.

mod edit;
mod json;
mod lexer;
mod statement;
mod syntax;

pub use edit::{CellValue, EditableColumn, EditableTable, RowEdit, identifier, update_row_sql};
pub use lexer::SqlDialect;
pub use statement::{Statement, StatementKind};
pub use syntax::{StatementRisk, SyntaxKind, TextSpan};
