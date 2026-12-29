//! Lectura superficial de SQL: lo justo para clasificar, separar y colorear
//! sentencias sin un analizador completo.

mod edit;
mod json;
mod lexer;
mod refine;
mod statement;
mod syntax;

pub use edit::{
    CellValue, EditableColumn, EditableTable, RowEdit, delete_row_sql, identifier, insert_row_sql,
    lookup_sql, update_row_sql,
};
pub use json::duplicate_row_json;
pub use lexer::SqlDialect;
pub use refine::refine_sql;
pub use statement::{Statement, StatementKind};
pub use syntax::{StatementRisk, SyntaxKind, TextSpan};
