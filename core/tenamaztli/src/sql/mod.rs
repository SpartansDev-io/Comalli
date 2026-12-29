//! Lectura superficial de SQL: lo justo para clasificar, separar y colorear
//! sentencias sin un analizador completo.

mod edit;
mod json;
pub mod json_syntax;
mod lexer;
mod refine;
mod statement;
mod structure;
mod syntax;

pub use edit::{
    CellValue, EditableColumn, EditableTable, RowEdit, delete_row_sql, identifier, insert_row_sql,
    literal, lookup_sql, update_row_sql,
};
pub use json::duplicate_row_json;
pub use json_syntax::bracket_kind;
pub use lexer::SqlDialect;
pub use refine::refine_sql;
pub use statement::{Statement, StatementKind};
pub use structure::{drop_object_sql, mysql_columns, replace_object_sql, table_change_sql};
pub use syntax::{StatementRisk, SyntaxKind, TextSpan, Utf16Converter};
