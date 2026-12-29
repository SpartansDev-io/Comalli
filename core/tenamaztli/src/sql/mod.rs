//! Lectura superficial de SQL: lo justo para clasificar, separar y colorear
//! sentencias sin un analizador completo.

mod edit;
mod lexer;
mod statement;
mod syntax;

pub use edit::{CellEdit, CellValue, EditableColumn, EditableTable, identifier, update_cell_sql};
pub use lexer::SqlDialect;
pub use statement::{Statement, StatementKind};
pub use syntax::{StatementRisk, SyntaxKind, TextSpan};
