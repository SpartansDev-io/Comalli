use mysql_async::prelude::Queryable;
use mysql_async::{Conn, Row, params};

use super::{DIALECT, KillSwitch, MAX_DESCRIBED_COLUMNS, MySqlDriver, time_limit_sql};
use crate::driver::{EXPORT_TIMEOUT, QUERY_TIMEOUT};
use crate::error::{ConnectionError, Result};
use crate::sql::{identifier, mysql_columns};
use crate::structure::{
    AlterRequest, DatabaseObject, ForeignKey, IndexDefinition, ObjectKind, TablePath,
    TableStructure, object_not_found,
};

impl MySqlDriver {
    pub async fn read_structure(&self, table: &TablePath) -> Result<TableStructure> {
        let mut connection = self.connection(Some(&table.database)).await?;
        let query = format!("SHOW CREATE TABLE {}", table.sql(DIALECT));
        let definition = first_text(&mut connection, query, "Create Table").await?;
        let Some(definition) = definition else {
            return Err(object_not_found(&table.name));
        };
        Ok(TableStructure {
            columns: mysql_columns(&definition),
            indexes: read_indexes(&mut connection, table).await?,
            foreign_keys: read_foreign_keys(&mut connection, table).await?,
            definition: Some(definition),
        })
    }

    pub async fn read_objects(&self, database: Option<&str>) -> Result<Vec<DatabaseObject>> {
        let mut connection = self.connection(database).await?;
        let query = format!(
            "SELECT routine_type, routine_name, NULL FROM information_schema.routines
                 WHERE routine_schema = DATABASE()
             UNION ALL SELECT 'TRIGGER', trigger_name, event_object_table
                 FROM information_schema.triggers WHERE trigger_schema = DATABASE()
             UNION ALL SELECT 'EVENT', event_name, NULL
                 FROM information_schema.events WHERE event_schema = DATABASE()
             UNION ALL SELECT 'VIEW', table_name, NULL
                 FROM information_schema.views WHERE table_schema = DATABASE()
             ORDER BY 1, 2 LIMIT {MAX_DESCRIBED_COLUMNS}"
        );
        let objects = connection.query_map(query, |(kind, name, table): (String, _, _)| {
            DatabaseObject {
                kind: match kind.as_str() {
                    "PROCEDURE" => ObjectKind::Procedure,
                    "FUNCTION" => ObjectKind::Function,
                    "TRIGGER" => ObjectKind::Trigger,
                    "EVENT" => ObjectKind::Event,
                    _ => ObjectKind::View,
                },
                schema: None,
                name,
                table,
                arguments: None,
            }
        });
        Ok(objects.await?)
    }

    pub async fn read_definition(
        &self,
        database: Option<&str>,
        object: &DatabaseObject,
    ) -> Result<String> {
        let mut connection = self.connection(database).await?;
        let column = match object.kind {
            ObjectKind::View => "Create View",
            ObjectKind::Procedure => "Create Procedure",
            ObjectKind::Function => "Create Function",
            ObjectKind::Trigger => "SQL Original Statement",
            ObjectKind::Event => "Create Event",
        };
        let query = format!(
            "SHOW CREATE {} {}",
            object.kind.keyword(),
            identifier(&object.name, DIALECT)
        );
        first_text(&mut connection, query, column)
            .await?
            .ok_or_else(|| object_not_found(&object.name))
    }

    pub async fn run_alter(&self, request: &AlterRequest) -> Result<()> {
        if self.config.read_only {
            return Err(ConnectionError::ReadOnly);
        }
        if self.transaction.is_open().await {
            // La transacción puede tener bloqueada esa misma tabla.
            return Err(ConnectionError::InvalidQuery {
                detail: "hay una transacción abierta: confírmala o deshazla antes".into(),
            });
        }
        let mut connection = self.connection(request.target.as_deref()).await?;
        let mut kill_switch = KillSwitch::new(connection.id(), self.options()?);
        connection
            .query_drop(time_limit_sql(EXPORT_TIMEOUT))
            .await?;
        let outcome = run_statements(&mut connection, request).await;
        connection.query_drop(time_limit_sql(QUERY_TIMEOUT)).await?;
        kill_switch.disarm();
        outcome
    }
}

async fn run_statements(connection: &mut Conn, request: &AlterRequest) -> Result<()> {
    for (index, statement) in request.statements.iter().enumerate() {
        let Err(error) = connection.query_drop(statement).await else {
            continue;
        };
        let Some(undo) = request.undo.as_ref().filter(|_| index > 0) else {
            return Err(error.into());
        };
        let failure = ConnectionError::from(error);
        return match connection.query_drop(undo).await {
            Ok(()) => Err(failure),
            Err(undo_error) => Err(ConnectionError::Server {
                detail: format!(
                    "{failure}. Tampoco se pudo restaurar lo anterior: {undo_error}. \
                     Copia el código antes de cerrar."
                ),
            }),
        };
    }
    Ok(())
}

async fn first_text(connection: &mut Conn, query: String, column: &str) -> Result<Option<String>> {
    let row: Option<Row> = connection.query_first(query).await?;
    // Sin permiso, la columna llega en NULL.
    Ok(row.and_then(|row| row.get_opt::<String, _>(column)?.ok()))
}

async fn read_indexes(connection: &mut Conn, table: &TablePath) -> Result<Vec<IndexDefinition>> {
    let entries: Vec<(String, String, bool)> = connection
        .exec(
            "SELECT index_name, COALESCE(column_name, '(expresión)'), non_unique = 0
             FROM information_schema.statistics
             WHERE table_schema = :database AND table_name = :name
             ORDER BY index_name <> 'PRIMARY', index_name, seq_in_index",
            params! { "database" => &table.database, "name" => &table.name },
        )
        .await?;
    let mut indexes: Vec<IndexDefinition> = Vec::new();
    for (name, column, is_unique) in entries {
        match indexes.last_mut() {
            Some(last) if last.name == name => last.columns.push(column),
            _ => indexes.push(IndexDefinition {
                is_primary: name == "PRIMARY",
                is_constraint: false,
                name,
                columns: vec![column],
                is_unique,
            }),
        }
    }
    Ok(indexes)
}

async fn read_foreign_keys(connection: &mut Conn, table: &TablePath) -> Result<Vec<ForeignKey>> {
    type Entry = (String, String, String, String, String, String);
    let entries: Vec<Entry> = connection
        .exec(
            "SELECT k.constraint_name, k.column_name, k.referenced_table_schema,
                    k.referenced_table_name, k.referenced_column_name, r.delete_rule
             FROM information_schema.key_column_usage k
             JOIN information_schema.referential_constraints r
                 ON r.constraint_schema = k.constraint_schema
                 AND r.constraint_name = k.constraint_name AND r.table_name = k.table_name
             WHERE k.table_schema = :database AND k.table_name = :name
             ORDER BY k.constraint_name, k.ordinal_position",
            params! { "database" => &table.database, "name" => &table.name },
        )
        .await?;
    let mut keys: Vec<ForeignKey> = Vec::new();
    for (name, column, database, referenced, target, on_delete) in entries {
        match keys.last_mut() {
            Some(last) if last.name == name => {
                last.columns.push(column);
                last.referenced_columns.push(target);
            }
            _ => keys.push(ForeignKey {
                name,
                columns: vec![column],
                table: TablePath {
                    database,
                    schema: None,
                    name: referenced,
                },
                referenced_columns: vec![target],
                on_delete,
            }),
        }
    }
    Ok(keys)
}
