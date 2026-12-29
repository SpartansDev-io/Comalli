use super::pool::{Session, time_limit_sql};
use super::{MAX_DESCRIBED_COLUMNS, PostgresDriver, USER_TABLES};
use crate::driver::EXPORT_TIMEOUT;
use crate::error::{ConnectionError, Result};
use crate::sql::{SqlDialect, literal};
use crate::structure::{
    AlterRequest, ColumnDefinition, DatabaseObject, ForeignKey, IndexDefinition, ObjectKind,
    TablePath, TableStructure, object_not_found,
};

const NOT_FROM_EXTENSION: &str = "NOT EXISTS (SELECT 1 FROM pg_depend d \
     WHERE d.objid = o.oid AND d.deptype = 'e')";
const USER_SCHEMA: &str = "n.nspname NOT LIKE 'pg\\_%' AND n.nspname <> 'information_schema'";

impl PostgresDriver {
    pub async fn read_structure(&self, table: &TablePath) -> Result<TableStructure> {
        let session = self.session(Some(&table.database)).await?;
        let id = format!(
            "{}::regclass",
            literal(&table.sql(SqlDialect::Postgres), SqlDialect::Postgres)
        );
        let structure = TableStructure {
            columns: read_columns(&session, &id).await?,
            indexes: read_indexes(&session, &id).await?,
            foreign_keys: read_foreign_keys(&session, &id, &table.database).await?,
            definition: None,
        };
        self.pool.get()?.recycle(session);
        Ok(structure)
    }

    pub async fn read_objects(&self, database: Option<&str>) -> Result<Vec<DatabaseObject>> {
        let session = self.session(database).await?;
        let query = format!(
            "SELECT CASE o.prokind WHEN 'p' THEN 'p' ELSE 'f' END, n.nspname::text, \
                 o.proname::text, NULL::text, pg_get_function_identity_arguments(o.oid) \
             FROM pg_proc o JOIN pg_namespace n ON n.oid = o.pronamespace \
             WHERE o.prokind IN ('f', 'p') AND {USER_SCHEMA} AND {NOT_FROM_EXTENSION} \
             UNION ALL SELECT 't', n.nspname::text, o.tgname::text, c.relname::text, NULL \
             {USER_TABLES} JOIN pg_trigger o ON o.tgrelid = c.oid AND NOT o.tgisinternal \
             UNION ALL SELECT 'v', n.nspname::text, o.relname::text, NULL, NULL \
             FROM pg_class o JOIN pg_namespace n ON n.oid = o.relnamespace \
             WHERE o.relkind = 'v' AND {USER_SCHEMA} AND {NOT_FROM_EXTENSION} \
             ORDER BY 1, 2, 3, 5 LIMIT {MAX_DESCRIBED_COLUMNS}"
        );
        let mut objects = Vec::new();
        for row in session.client().query_typed(&query, &[]).await? {
            let kind: String = row.try_get(0)?;
            objects.push(DatabaseObject {
                kind: match kind.as_str() {
                    "p" => ObjectKind::Procedure,
                    "f" => ObjectKind::Function,
                    "t" => ObjectKind::Trigger,
                    _ => ObjectKind::View,
                },
                schema: row.try_get(1)?,
                name: row.try_get(2)?,
                table: row.try_get(3)?,
                arguments: row.try_get(4)?,
            });
        }
        self.pool.get()?.recycle(session);
        Ok(objects)
    }

    pub async fn read_definition(
        &self,
        database: Option<&str>,
        object: &DatabaseObject,
    ) -> Result<String> {
        let text = |value: &str| literal(value, SqlDialect::Postgres);
        let schema = text(object.schema.as_deref().unwrap_or("public"));
        let name = text(&object.name);
        let query = match object.kind {
            ObjectKind::Procedure | ObjectKind::Function => format!(
                "SELECT pg_get_functiondef(o.oid) FROM pg_proc o \
                 JOIN pg_namespace n ON n.oid = o.pronamespace \
                 WHERE n.nspname = {schema} AND o.proname = {name} \
                     AND pg_get_function_identity_arguments(o.oid) = {}",
                text(object.arguments.as_deref().unwrap_or_default())
            ),
            ObjectKind::Trigger => format!(
                "SELECT pg_get_triggerdef(o.oid, true) FROM pg_trigger o \
                 JOIN pg_class c ON c.oid = o.tgrelid \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = {schema} AND o.tgname = {name} AND c.relname = {}",
                text(object.table.as_deref().unwrap_or_default())
            ),
            ObjectKind::View => format!(
                "SELECT format(E'CREATE OR REPLACE VIEW %I.%I AS\\n%s', n.nspname, o.relname, \
                     pg_get_viewdef(o.oid, true)) \
                 FROM pg_class o JOIN pg_namespace n ON n.oid = o.relnamespace \
                 WHERE n.nspname = {schema} AND o.relname = {name} AND o.relkind = 'v'"
            ),
            ObjectKind::Event => return Err(object_not_found(&object.name)),
        };
        let session = self.session(database).await?;
        let rows = session.client().query_typed(&query, &[]).await?;
        self.pool.get()?.recycle(session);
        let row = rows.first().ok_or_else(|| object_not_found(&object.name))?;
        Ok(row.try_get(0)?)
    }

    /// Todo dentro de una transacción, que aquí también abarca la estructura.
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
        let session = self.session(request.target.as_deref()).await?;
        let mut kill_switch = self.pool.get()?.kill_switch(&session);
        let client = session.client();
        client
            .batch_execute(&format!("{}; BEGIN", time_limit_sql(EXPORT_TIMEOUT)))
            .await?;
        let mut outcome = Ok(());
        for statement in &request.statements {
            outcome = client.batch_execute(statement).await;
            if outcome.is_err() {
                break;
            }
        }
        let end = if outcome.is_ok() {
            "COMMIT"
        } else {
            "ROLLBACK"
        };
        let ended = client.batch_execute(end).await;
        kill_switch.disarm();
        outcome?;
        ended?;
        self.reset(session).await
    }
}

async fn read_columns(session: &Session, table: &str) -> Result<Vec<ColumnDefinition>> {
    let query = format!(
        "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, \
             CASE WHEN a.attgenerated = '' THEN pg_get_expr(d.adbin, d.adrelid) END, \
             CASE WHEN a.attidentity <> '' THEN 'IDENTITY' \
                  WHEN a.attgenerated <> '' \
                  THEN 'GENERATED: ' || pg_get_expr(d.adbin, d.adrelid) ELSE '' END \
         FROM pg_attribute a \
         LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
         WHERE a.attrelid = {table} AND a.attnum > 0 AND NOT a.attisdropped \
         ORDER BY a.attnum"
    );
    let mut columns = Vec::new();
    for row in session.client().query_typed(&query, &[]).await? {
        columns.push(ColumnDefinition {
            name: row.try_get(0)?,
            data_type: row.try_get(1)?,
            is_nullable: row.try_get(2)?,
            default_value: row.try_get(3)?,
            extra: row.try_get(4)?,
        });
    }
    Ok(columns)
}

async fn read_indexes(session: &Session, table: &str) -> Result<Vec<IndexDefinition>> {
    let query = format!(
        "SELECT x.relname::text, i.indisunique, i.indisprimary, \
             EXISTS (SELECT 1 FROM pg_constraint k \
                 WHERE k.conindid = x.oid AND k.contype IN ('p', 'u', 'x')), \
             ARRAY(SELECT pg_get_indexdef(i.indexrelid, position, true) \
                 FROM generate_series(1, i.indnkeyatts::int) AS position) \
         FROM pg_index i JOIN pg_class x ON x.oid = i.indexrelid \
         WHERE i.indrelid = {table} ORDER BY NOT i.indisprimary, x.relname"
    );
    let mut indexes = Vec::new();
    for row in session.client().query_typed(&query, &[]).await? {
        indexes.push(IndexDefinition {
            name: row.try_get(0)?,
            is_unique: row.try_get(1)?,
            is_primary: row.try_get(2)?,
            is_constraint: row.try_get(3)?,
            columns: row.try_get(4)?,
        });
    }
    Ok(indexes)
}

async fn read_foreign_keys(
    session: &Session,
    table: &str,
    database: &str,
) -> Result<Vec<ForeignKey>> {
    let columns = |table: &str, positions: &str| {
        format!(
            "ARRAY(SELECT a.attname::text FROM unnest({positions}) WITH ORDINALITY AS p (number, place) \
             JOIN pg_attribute a ON a.attrelid = {table} AND a.attnum = p.number ORDER BY p.place)"
        )
    };
    let query = format!(
        "SELECT k.conname::text, {}, n.nspname::text, r.relname::text, {}, \
             CASE k.confdeltype WHEN 'c' THEN 'CASCADE' WHEN 'n' THEN 'SET NULL' \
                 WHEN 'd' THEN 'SET DEFAULT' WHEN 'r' THEN 'RESTRICT' ELSE 'NO ACTION' END \
         FROM pg_constraint k JOIN pg_class r ON r.oid = k.confrelid \
         JOIN pg_namespace n ON n.oid = r.relnamespace \
         WHERE k.conrelid = {table} AND k.contype = 'f' ORDER BY 1",
        columns("k.conrelid", "k.conkey"),
        columns("k.confrelid", "k.confkey"),
    );
    let mut keys = Vec::new();
    for row in session.client().query_typed(&query, &[]).await? {
        keys.push(ForeignKey {
            name: row.try_get(0)?,
            columns: row.try_get(1)?,
            table: TablePath {
                database: database.to_owned(),
                schema: row.try_get(2)?,
                name: row.try_get(3)?,
            },
            referenced_columns: row.try_get(4)?,
            on_delete: row.try_get(5)?,
        });
    }
    Ok(keys)
}
