use crate::sql::SqlDialect;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TablePath {
    pub database: String,
    /// Solo en `PostgreSQL`.
    pub schema: Option<String>,
    pub name: String,
}

/// Todo lo que define a una tabla.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct TableStructure {
    pub columns: Vec<ColumnDefinition>,
    pub indexes: Vec<IndexDefinition>,
    pub foreign_keys: Vec<ForeignKey>,
    /// Solo en `MySQL`, que sabe escribirlo.
    pub definition: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ColumnDefinition {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    /// Una expresión SQL: un texto lleva comillas.
    pub default_value: Option<String>,
    /// Lo que no se edita por separado, como `AUTO_INCREMENT` o el comentario.
    pub extra: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IndexDefinition {
    pub name: String,
    pub columns: Vec<String>,
    pub is_unique: bool,
    pub is_primary: bool,
    /// En `PostgreSQL`, pertenece a una restricción y se borra con ella.
    pub is_constraint: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ForeignKey {
    pub name: String,
    pub columns: Vec<String>,
    pub table: TablePath,
    pub referenced_columns: Vec<String>,
    /// Como `CASCADE` o `NO ACTION`.
    pub on_delete: String,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum TableChange {
    Rename {
        name: String,
    },
    AddColumn {
        column: ColumnDefinition,
    },
    ChangeColumn {
        original: ColumnDefinition,
        edited: ColumnDefinition,
    },
    DropColumn {
        name: String,
    },
    AddIndex {
        index: IndexDefinition,
    },
    DropIndex {
        index: IndexDefinition,
    },
    AddForeignKey {
        key: ForeignKey,
    },
    DropForeignKey {
        name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ObjectKind {
    View,
    Procedure,
    Function,
    Trigger,
    Event,
}

impl ObjectKind {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::View => "VIEW",
            Self::Procedure => "PROCEDURE",
            Self::Function => "FUNCTION",
            Self::Trigger => "TRIGGER",
            Self::Event => "EVENT",
        }
    }
}

/// Código guardado en la base.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct DatabaseObject {
    pub kind: ObjectKind,
    /// Solo en `PostgreSQL`.
    pub schema: Option<String>,
    pub name: String,
    /// La tabla de un trigger.
    pub table: Option<String>,
    /// En `PostgreSQL` distinguen a las funciones con el mismo nombre.
    pub arguments: Option<String>,
}

/// Cambios de estructura, que se aplican todos o ninguno donde el servidor lo
/// permite.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AlterRequest {
    pub id: String,
    pub target: Option<String>,
    /// Órdenes en JSON para `MongoDB`.
    pub statements: Vec<String>,
    /// Devuelve lo que había si falla algo después de la primera sentencia, porque
    /// `MySQL` no puede deshacerla.
    pub undo: Option<String>,
}

pub fn object_not_found(name: &str) -> crate::error::ConnectionError {
    crate::error::ConnectionError::Server {
        detail: format!("No se pudo leer «{name}»: ya no existe o falta permiso para verlo."),
    }
}

impl TablePath {
    pub fn sql(&self, dialect: SqlDialect) -> String {
        // Una conexión de PostgreSQL solo alcanza su propia base.
        let container = match dialect {
            SqlDialect::MySql => Some(&self.database),
            SqlDialect::Postgres => self.schema.as_ref(),
        };
        let name = |name: &str| crate::sql::identifier(name, dialect);
        container.map_or_else(String::new, |container| name(container) + ".") + &name(&self.name)
    }
}
