mod pool;
mod reader;
mod structure;

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use tokio_postgres::error::SqlState;
use tokio_postgres::{Error, SimpleQueryMessage};

use self::pool::{DatabasePool, KillSwitch, Session, session_reset, time_limit_sql};
use self::reader::{export_rows, read_page, read_row};
use super::slot::Slot;
use super::transaction::{TransactionSlot, TransactionTurn};
use super::{DatabaseDriver, EXPORT_TIMEOUT, QUERY_TIMEOUT, json_document, parse_offset};
use crate::config::ConnectionConfig;
use crate::error::{ConnectionError, Result};
use crate::query::{
    ExportSummary, QueryPage, QueryRequest, RowDocument, RowRequest, TransactionMode,
};
use crate::route::Route;
use crate::schema::{ColumnInfo, ColumnReference, IndexInfo, TableInfo, TableName};
use crate::sql::{SqlDialect, Statement, StatementKind, refine_sql};
use crate::structure::{AlterRequest, DatabaseObject, TablePath, TableStructure};

const DIALECT: SqlDialect = SqlDialect::Postgres;
/// La que existe en casi cualquier servidor.
const DEFAULT_DATABASE: &str = "postgres";
/// Una base con más columnas completa el autocompletado con las primeras.
const MAX_DESCRIBED_COLUMNS: i64 = 10_000;

pub struct PostgresDriver {
    config: ConnectionConfig,
    route: Route,
    pool: Slot<Arc<DatabasePool>>,
    transaction: TransactionSlot<Session>,
}

/// Qué rodea a la sentencia mientras se ejecuta.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Una transacción `READ ONLY` que siempre se deshace: ni una función puede
    /// escribir ni un `set_config` quitar el modo.
    ReadOnly,
    /// Una transacción abierta para esta operación.
    New,
    /// La transacción que ya estaba abierta.
    Open,
    Autocommit,
}

struct Lease<'a> {
    kill_switch: KillSwitch,
    session: Session,
    turn: Option<TransactionTurn<'a, Session>>,
    scope: Scope,
}

impl PostgresDriver {
    pub fn new(config: ConnectionConfig, route: Route) -> Self {
        Self {
            config,
            route,
            pool: Slot::empty(),
            transaction: TransactionSlot::empty(),
        }
    }

    async fn session(&self, target: Option<&str>) -> Result<Session> {
        self.pool.get()?.session(self.database(target)).await
    }

    fn database<'a>(&'a self, target: Option<&'a str>) -> &'a str {
        target
            .or(self.config.database.as_deref())
            .unwrap_or(DEFAULT_DATABASE)
    }

    async fn lease(&self, target: Option<&str>, mode: TransactionMode) -> Result<Lease<'_>> {
        let pool = self.pool.get()?;
        let mut turn = self.transaction.turn().await;
        let (session, turn, scope) = if let Some(session) = turn.take() {
            let database = self.database(target);
            if session.database() != database {
                let detail = other_database(session.database(), database);
                turn.keep(session);
                return Err(ConnectionError::InvalidQuery { detail });
            }
            (session, Some(turn), Scope::Open)
        } else if mode == TransactionMode::Required {
            return Err(ConnectionError::TransactionLost);
        } else if mode == TransactionMode::Ensure && !self.config.read_only {
            (self.session(target).await?, Some(turn), Scope::New)
        } else {
            // Sin transacción abierta, las consultas corren en paralelo.
            drop(turn);
            let scope = if self.config.read_only {
                Scope::ReadOnly
            } else {
                Scope::Autocommit
            };
            (self.session(target).await?, None, scope)
        };
        let lease = Lease {
            kill_switch: pool.kill_switch(&session),
            session,
            turn,
            scope,
        };
        lease.begin().await?;
        Ok(lease)
    }

    /// Cierra lo que abrió `lease` y devuelve si la transacción nueva sigue
    /// abierta, a la espera de confirmarse.
    async fn release(&self, mut lease: Lease<'_>, effect: Effect) -> Result<bool> {
        lease.kill_switch.disarm();
        let client = lease.session.client();
        match lease.scope {
            Scope::ReadOnly => client.batch_execute("ROLLBACK").await?,
            Scope::New if effect != Effect::ChangedRows => {
                client.batch_execute("ROLLBACK").await?;
            }
            // Sin esto, un error dejaría inservible el resto de la transacción.
            Scope::Open if effect == Effect::Failed => {
                client
                    .batch_execute("ROLLBACK TO SAVEPOINT comalli")
                    .await?;
            }
            Scope::New | Scope::Open | Scope::Autocommit => {}
        }
        let could_stay_open = match lease.scope {
            Scope::ReadOnly => false,
            Scope::New | Scope::Open => true,
            Scope::Autocommit => effect != Effect::Read,
        };
        if could_stay_open && is_in_transaction(&lease.session).await? {
            let mut turn = match lease.turn {
                Some(turn) => turn,
                None => self.transaction.turn().await,
            };
            turn.keep(lease.session);
            return Ok(lease.scope == Scope::New);
        }
        if could_stay_open {
            self.reset(lease.session).await?;
        } else {
            self.pool.get()?.recycle(lease.session);
        }
        Ok(false)
    }

    async fn reset(&self, session: Session) -> Result<()> {
        session.client().batch_execute(&session_reset()).await?;
        self.pool.get()?.recycle(session);
        Ok(())
    }
}

impl Lease<'_> {
    async fn begin(&self) -> Result<()> {
        let statement = match self.scope {
            Scope::ReadOnly => "BEGIN READ ONLY",
            Scope::New => "BEGIN",
            Scope::Open => "SAVEPOINT comalli",
            Scope::Autocommit => return Ok(()),
        };
        Ok(self.session.client().batch_execute(statement).await?)
    }
}

/// Lo que se sabe de una operación al terminar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Read,
    ChangedRows,
    /// Escribió, pero sin tocar ninguna fila.
    ChangedNothing,
    Failed,
}

impl Effect {
    fn of_read<T>(outcome: &Result<T>) -> Self {
        if outcome.is_ok() {
            Self::Read
        } else {
            Self::Failed
        }
    }

    /// Una escritura dentro de un `WITH` informa las filas de la consulta
    /// exterior, así que cero no garantiza que nada cambió.
    fn of_query(outcome: &Result<QueryPage>, kind: StatementKind) -> Self {
        match outcome {
            Err(_) => Self::Failed,
            Ok(_) if kind != StatementKind::Write => Self::Read,
            Ok(page) if page.affected_rows == Some(0) && page.columns.is_empty() => {
                Self::ChangedNothing
            }
            Ok(_) => Self::ChangedRows,
        }
    }
}

fn other_database(open: &str, wanted: &str) -> String {
    format!(
        "hay una transacción abierta en «{open}»: confírmala o deshazla antes de consultar «{wanted}»"
    )
}

/// Dentro de una transacción, `now()` es el momento en que empezó. Solo sirve en
/// el protocolo simple: el extendido reparte una consulta en varios momentos.
async fn is_in_transaction(session: &Session) -> Result<bool> {
    let query = "SELECT now() <> statement_timestamp()";
    let messages = session.client().simple_query(query).await?;
    Ok(messages
        .iter()
        .any(|message| matches!(message, SimpleQueryMessage::Row(row) if row.get(0) == Some("t"))))
}

#[async_trait]
impl DatabaseDriver for PostgresDriver {
    async fn connect(&self) -> Result<()> {
        let pool = DatabasePool::new(&self.config, &self.route)?;
        self.pool.set(Arc::new(pool));
        self.ping().await
    }

    async fn ping(&self) -> Result<()> {
        let session = self.session(None).await?;
        session.client().check_connection().await?;
        self.pool.get()?.recycle(session);
        Ok(())
    }

    async fn server_version(&self) -> Result<String> {
        let session = self.session(None).await?;
        let query = "SELECT current_setting('server_version')";
        let row = session.client().query_typed_one(query, &[]).await?;
        self.pool.get()?.recycle(session);
        Ok(row.try_get(0)?)
    }

    async fn list_targets(&self) -> Result<Vec<String>> {
        let session = self.session(None).await?;
        let query = "SELECT datname::text FROM pg_database \
             WHERE datallowconn AND NOT datistemplate \
                 AND has_database_privilege(oid, 'CONNECT') \
             ORDER BY 1";
        let rows = session.client().query_typed(query, &[]).await?;
        self.pool.get()?.recycle(session);
        let names = rows.iter().map(|row| row.try_get(0));
        Ok(names.collect::<std::result::Result<_, _>>()?)
    }

    async fn describe(&self, target: Option<String>) -> Result<Vec<TableInfo>> {
        let session = self.session(target.as_deref()).await?;
        let mut tables = TableInfo::group(read_columns(&session).await?);
        TableInfo::add_indexes(&mut tables, read_indexes(&session).await?);
        TableInfo::add_references(&mut tables, read_references(&session).await?);
        self.pool.get()?.recycle(session);
        Ok(tables)
    }

    async fn query(&self, request: QueryRequest) -> Result<QueryPage> {
        let text = refine_sql(&request.text, DIALECT, &request.refinement)?;
        let statement = Statement::parse(&text, DIALECT)?;
        if self.config.read_only && statement.kind == StatementKind::Write {
            return Err(ConnectionError::ReadOnly);
        }
        let offset = parse_offset(request.cursor.as_deref())?;
        let lease = self
            .lease(request.target.as_deref(), request.transaction)
            .await?;
        let outcome = read_page(lease.session.client(), &statement, offset).await;
        let effect = Effect::of_query(&outcome, statement.kind);
        let released = self.release(lease, effect).await;
        // Si la consulta falló, su error explica más que el de cerrarla.
        let mut page = outcome?;
        page.started_transaction = released?;
        if self.config.read_only {
            page.editable = None;
        }
        Ok(page)
    }

    async fn structure(&self, table: TablePath) -> Result<TableStructure> {
        self.read_structure(&table).await
    }

    async fn objects(&self, target: Option<String>) -> Result<Vec<DatabaseObject>> {
        self.read_objects(target.as_deref()).await
    }

    async fn definition(&self, target: Option<String>, object: DatabaseObject) -> Result<String> {
        self.read_definition(target.as_deref(), &object).await
    }

    async fn alter(&self, request: AlterRequest) -> Result<()> {
        self.run_alter(&request).await
    }

    async fn full_row(&self, request: RowRequest) -> Result<RowDocument> {
        let text = refine_sql(&request.query.text, DIALECT, &request.query.refinement)?;
        let statement = Statement::parse_read(&text, DIALECT)?;
        let offset = parse_offset(request.query.cursor.as_deref())? + request.index as usize;
        let lease = self
            .lease(request.query.target.as_deref(), request.query.transaction)
            .await?;
        let client = lease.session.client();
        let outcome = read_row(client, &statement, offset, &request.cells).await;
        let released = self.release(lease, Effect::of_read(&outcome)).await;
        let row = outcome?;
        released?;
        Ok(json_document(row))
    }

    async fn export(
        &self,
        request: QueryRequest,
        _columns: Vec<String>,
        path: PathBuf,
    ) -> Result<ExportSummary> {
        let text = refine_sql(&request.text, DIALECT, &request.refinement)?;
        let statement = Statement::parse_read(&text, DIALECT)?;
        let lease = self
            .lease(request.target.as_deref(), request.transaction)
            .await?;
        let client = lease.session.client();
        client
            .batch_execute(&time_limit_sql(EXPORT_TIMEOUT))
            .await?;
        let outcome = export_rows(client, &statement, path).await;
        if outcome.is_ok() {
            client.batch_execute(&time_limit_sql(QUERY_TIMEOUT)).await?;
        }
        let released = self.release(lease, Effect::of_read(&outcome)).await;
        let summary = outcome?;
        released?;
        Ok(summary)
    }

    async fn has_open_transaction(&self) -> bool {
        self.transaction.is_open().await
    }

    async fn end_transaction(&self, commit: bool) -> Result<()> {
        let pinned = self.transaction.turn().await.take();
        let session = pinned.ok_or(ConnectionError::TransactionLost)?;
        let statement = if commit { "COMMIT" } else { "ROLLBACK" };
        session.client().batch_execute(statement).await?;
        self.reset(session).await
    }

    async fn disconnect(&self) {
        drop(self.transaction.turn().await.take());
        if let Some(pool) = self.pool.take() {
            pool.close();
        }
    }
}

const USER_TABLES: &str = "FROM pg_class c \
     JOIN pg_namespace n ON n.oid = c.relnamespace \
         AND n.nspname NOT LIKE 'pg\\_%' AND n.nspname <> 'information_schema'";

async fn read_columns(session: &Session) -> Result<Vec<(TableName, ColumnInfo)>> {
    let query = format!(
        "SELECT n.nspname::text, c.relname::text, a.attname::text, \
             format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, \
             a.attnum = ANY (coalesce(i.indkey::int2[], '{{}}')) \
         {USER_TABLES} \
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
         LEFT JOIN pg_index i ON i.indrelid = c.oid AND i.indisprimary \
         WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') \
         ORDER BY n.nspname <> 'public', n.nspname, c.relname, a.attnum \
         LIMIT {MAX_DESCRIBED_COLUMNS}"
    );
    let mut columns = Vec::new();
    for row in session.client().query_typed(&query, &[]).await? {
        let column = ColumnInfo {
            name: row.try_get(2)?,
            data_type: row.try_get(3)?,
            is_nullable: row.try_get(4)?,
            is_primary_key: row.try_get(5)?,
            reference: None,
        };
        columns.push((table_name(&row)?, column));
    }
    Ok(columns)
}

async fn read_indexes(session: &Session) -> Result<Vec<(TableName, IndexInfo)>> {
    let query = format!(
        "SELECT n.nspname::text, c.relname::text, x.relname::text, i.indisunique, \
             pg_get_indexdef(i.indexrelid, position::int, false) \
         {USER_TABLES} \
         JOIN pg_index i ON i.indrelid = c.oid \
         JOIN pg_class x ON x.oid = i.indexrelid \
         CROSS JOIN generate_series(1, i.indnkeyatts) AS position \
         ORDER BY n.nspname, c.relname, x.relname, position LIMIT {MAX_DESCRIBED_COLUMNS}"
    );
    let mut indexes = Vec::new();
    for row in session.client().query_typed(&query, &[]).await? {
        let index = IndexInfo {
            name: row.try_get(2)?,
            is_unique: row.try_get(3)?,
            columns: vec![row.try_get(4)?],
        };
        indexes.push((table_name(&row)?, index));
    }
    Ok(indexes)
}

async fn read_references(session: &Session) -> Result<Vec<(TableName, String, ColumnReference)>> {
    let query = format!(
        "SELECT n.nspname::text, c.relname::text, a.attname::text, \
             rn.nspname::text, r.relname::text, ra.attname::text, current_database()::text \
         {USER_TABLES} \
         JOIN pg_constraint k ON k.conrelid = c.oid AND k.contype = 'f' \
             AND cardinality(k.conkey) = 1 \
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.conkey[1] \
         JOIN pg_class r ON r.oid = k.confrelid \
         JOIN pg_namespace rn ON rn.oid = r.relnamespace \
         JOIN pg_attribute ra ON ra.attrelid = r.oid AND ra.attnum = k.confkey[1] \
         LIMIT {MAX_DESCRIBED_COLUMNS}"
    );
    let mut references = Vec::new();
    for row in session.client().query_typed(&query, &[]).await? {
        let reference = ColumnReference {
            schema: row.try_get(3)?,
            table: row.try_get(4)?,
            column: row.try_get(5)?,
            database: row.try_get(6)?,
        };
        references.push((table_name(&row)?, row.try_get(2)?, reference));
    }
    Ok(references)
}

fn table_name(row: &tokio_postgres::Row) -> Result<TableName> {
    Ok(TableName {
        schema: row.try_get(0)?,
        name: row.try_get(1)?,
    })
}

impl From<Error> for ConnectionError {
    fn from(error: Error) -> Self {
        let Some(reason) = error.as_db_error() else {
            // El texto propio del error solo dice en qué paso ocurrió.
            let cause = std::error::Error::source(&error).map(ToString::to_string);
            let detail = cause.unwrap_or_else(|| error.to_string());
            return Self::Unreachable { detail };
        };
        let mut detail = reason.message().to_owned();
        for note in [reason.detail(), reason.hint()].into_iter().flatten() {
            detail.push_str(". ");
            detail.push_str(note);
        }
        let rejections = [
            SqlState::INVALID_PASSWORD,
            SqlState::INVALID_AUTHORIZATION_SPECIFICATION,
        ];
        if rejections.contains(reason.code()) {
            Self::Authentication { detail }
        } else {
            Self::Server { detail }
        }
    }
}
