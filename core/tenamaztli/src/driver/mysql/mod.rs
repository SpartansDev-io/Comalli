mod structure;

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use mysql_async::consts::{ColumnFlags, ColumnType, StatusFlags};
use mysql_async::prelude::{Protocol, Queryable};
use mysql_async::{
    Column, Conn, Error, OptsBuilder, Pool, PoolConstraints, PoolOpts, QueryResult, Row, SslOpts,
    Value,
};
use tokio::runtime::Handle;
use tokio::time::timeout;

use super::cell::{full_value, value_cell};
use super::slot::Slot;
use super::transaction::{TransactionSlot, TransactionTurn};
use super::{
    CONNECT_TIMEOUT, DatabaseDriver, EXPORT_LIMIT, EXPORT_TIMEOUT, IDLE_TIMEOUT,
    MAX_CONNECTIONS_PER_SERVER, PAGE_SIZE, QUERY_TIMEOUT, json_document, next_offset, parse_offset,
};
use crate::config::ConnectionConfig;
use crate::csv::CsvFile;
use crate::error::{ConnectionError, Result};
use crate::query::{
    ExportSummary, QueryPage, QueryRequest, RowDocument, RowRequest, TransactionMode,
};
use crate::route::Route;
use crate::schema::{ColumnInfo, ColumnReference, IndexInfo, TableInfo, TableName};
use crate::sql::{
    EditableColumn, EditableTable, SqlDialect, Statement, StatementKind, identifier, refine_sql,
};
use crate::structure::{AlterRequest, DatabaseObject, TablePath, TableStructure};

/// `ER_DBACCESS_DENIED`, `ER_ACCESS_DENIED` y `ER_ACCESS_DENIED_NO_PASSWORD`.
const ACCESS_DENIED_CODES: [u16; 3] = [1044, 1045, 1698];

/// La conexión que falta para el máximo queda reservada para cancelar.
const MAX_POOL_SIZE: usize = MAX_CONNECTIONS_PER_SERVER - 1;
/// Una base con más columnas completa el autocompletado con las primeras.
const MAX_DESCRIBED_COLUMNS: usize = 10_000;
const DIALECT: SqlDialect = SqlDialect::MySql;
const BINARY_CHARSET: u16 = 63;
const UNSUPPORTED_PREPARED_STATEMENT: u16 = 1295;

pub struct MySqlDriver {
    config: ConnectionConfig,
    route: Route,
    pool: Slot<Pool>,
    transaction: TransactionSlot<Conn>,
}

impl MySqlDriver {
    pub fn new(config: ConnectionConfig, route: Route) -> Self {
        Self {
            config,
            route,
            pool: Slot::empty(),
            transaction: TransactionSlot::empty(),
        }
    }

    fn options(&self) -> Result<OptsBuilder> {
        let limits = PoolConstraints::new(0, MAX_POOL_SIZE).ok_or_else(|| {
            ConnectionError::InvalidConfig {
                detail: "límites de pool inválidos".into(),
            }
        })?;
        let pool_options = PoolOpts::default()
            .with_constraints(limits)
            // Por defecto es cero: cada operación abriría un socket nuevo.
            .with_inactive_connection_ttl(IDLE_TIMEOUT);
        let config = &self.config;
        Ok(OptsBuilder::default()
            .ip_or_hostname(&self.route.host)
            .tcp_port(self.route.port)
            .user(config.username.as_ref())
            .pass(config.password.as_ref())
            .db_name(config.database.as_ref())
            // Sin esto el driver abre un segundo socket para migrar a uno Unix.
            .prefer_socket(false)
            .ssl_opts(config.use_tls.then(|| self.tls_options()))
            // Las consultas del editor rara vez se repiten: guardarlas gasta RAM
            // aquí y en el servidor.
            .stmt_cache_size(0)
            .setup(self.session_setup())
            .pool_opts(pool_options))
    }

    fn session_setup(&self) -> Vec<String> {
        let mut setup = vec![time_limit_sql(QUERY_TIMEOUT)];
        if self.config.read_only {
            setup.push("SET SESSION TRANSACTION READ ONLY".into());
        }
        setup
    }

    fn tls_options(&self) -> SslOpts {
        let roots = self.config.ca_path.iter();
        let options = SslOpts::default()
            .with_root_certs(roots.map(|path| PathBuf::from(path).into()).collect());
        if self.route.is_tunneled() {
            // El certificado lleva el nombre del servidor, no el del túnel.
            options.with_danger_tls_hostname_override(Some(self.config.host.clone()))
        } else {
            options
        }
    }

    async fn connection(&self, target: Option<&str>) -> Result<Conn> {
        let mut connection = self.pool.get()?.get_conn().await?;
        self.select_database(&mut connection, target).await?;
        Ok(connection)
    }

    async fn select_database(&self, connection: &mut Conn, target: Option<&str>) -> Result<()> {
        if let Some(database) = target.or(self.config.database.as_deref()) {
            let statement = format!("USE {}", identifier(database, DIALECT));
            connection.query_drop(statement).await?;
        }
        Ok(())
    }

    /// Conexión para una operación: la de la transacción abierta, si la hay.
    async fn lease(&self, target: Option<&str>, mode: TransactionMode) -> Result<Lease<'_>> {
        let mut turn = self.transaction.turn().await;
        let pinned = turn.take();
        let is_new = pinned.is_none() && mode == TransactionMode::Ensure;
        let (connection, turn) = if let Some(mut connection) = pinned {
            self.select_database(&mut connection, target).await?;
            (connection, Some(turn))
        } else if mode == TransactionMode::Required {
            return Err(ConnectionError::TransactionLost);
        } else if is_new {
            let mut connection = self.connection(target).await?;
            connection.query_drop("START TRANSACTION").await?;
            (connection, Some(turn))
        } else {
            // Sin transacción abierta, las consultas corren en paralelo.
            drop(turn);
            (self.connection(target).await?, None)
        };
        let kill_switch = KillSwitch::new(connection.id(), self.options()?);
        Ok(Lease {
            kill_switch,
            connection,
            turn,
            is_new,
        })
    }

    async fn release(&self, mut lease: Lease<'_>, kind: StatementKind) -> Result<()> {
        lease.kill_switch.disarm();
        if lease.turn.is_some() || kind == StatementKind::Write {
            self.settle(lease.connection, lease.turn).await?;
        }
        Ok(())
    }

    /// Un `BEGIN` deja la conexión apartada hasta que la transacción termine.
    async fn settle(
        &self,
        mut connection: Conn,
        mut turn: Option<TransactionTurn<'_, Conn>>,
    ) -> Result<()> {
        // El estado que acompaña a un error o a un conjunto de filas puede ser
        // anterior; el del `ping` siempre es el actual.
        connection.ping().await?;
        let is_open = connection.last_ok_packet().is_some_and(|packet| {
            packet
                .status_flags()
                .contains(StatusFlags::SERVER_STATUS_IN_TRANS)
        });
        if is_open {
            if turn.is_none() {
                turn = Some(self.transaction.turn().await);
            }
            if let Some(turn) = &mut turn {
                turn.keep(connection);
            }
        }
        Ok(())
    }

    async fn execute(
        &self,
        connection: &mut Conn,
        statement: &Statement<'_>,
        offset: usize,
    ) -> Result<QueryPage> {
        let sql = statement.page_sql(offset, PAGE_SIZE + 1);
        match connection.exec_iter(&sql, ()).await {
            Ok(result) => read_page(result, statement, offset).await,
            Err(error) if needs_text_protocol(&error) && !self.config.read_only => {
                read_page(connection.query_iter(sql).await?, statement, offset).await
            }
            Err(error) => Err(error.into()),
        }
    }
}

struct Lease<'a> {
    kill_switch: KillSwitch,
    connection: Conn,
    turn: Option<TransactionTurn<'a, Conn>>,
    /// La transacción se abrió para esta operación.
    is_new: bool,
}

/// Deshace la transacción recién abierta si no cambió nada: no habría qué
/// confirmar. Devuelve si sigue abierta.
async fn settle_new_transaction(
    lease: &mut Lease<'_>,
    outcome: &Result<QueryPage>,
) -> Result<bool> {
    if !lease.is_new {
        return Ok(false);
    }
    if matches!(outcome, Ok(page) if page.affected_rows != Some(0)) {
        return Ok(true);
    }
    let undone = lease.connection.query_drop("ROLLBACK").await;
    // Si la consulta falló, su error explica más que el de deshacer.
    if outcome.is_ok() {
        undone?;
    }
    Ok(false)
}

/// Detiene en el servidor una consulta abandonada, ya sea porque se canceló o
/// porque agotó su tiempo. Sin esto seguiría corriendo y ocupando su conexión.
struct KillSwitch {
    target: Option<(u32, OptsBuilder)>,
}

impl KillSwitch {
    fn new(connection_id: u32, options: OptsBuilder) -> Self {
        Self {
            target: Some((connection_id, options)),
        }
    }

    fn disarm(&mut self) {
        self.target = None;
    }
}

impl Drop for KillSwitch {
    fn drop(&mut self) {
        let Some((connection_id, options)) = self.target.take() else {
            return;
        };
        if let Ok(runtime) = Handle::try_current() {
            runtime.spawn(kill_query(connection_id, options));
        }
    }
}

/// Si falla no hay a quién avisar: la consulta termina por su propio límite.
async fn kill_query(connection_id: u32, options: OptsBuilder) {
    if let Ok(Ok(mut connection)) = timeout(CONNECT_TIMEOUT, Conn::new(options)).await {
        let _ = connection
            .query_drop(format!("KILL QUERY {connection_id}"))
            .await;
        let _ = connection.disconnect().await;
    }
}

#[async_trait]
impl DatabaseDriver for MySqlDriver {
    async fn connect(&self) -> Result<()> {
        self.pool.set(Pool::new(self.options()?));
        self.ping().await
    }

    async fn ping(&self) -> Result<()> {
        let mut connection = self.pool.get()?.get_conn().await?;
        Ok(connection.ping().await?)
    }

    async fn server_version(&self) -> Result<String> {
        let mut connection = self.pool.get()?.get_conn().await?;
        connection
            .query_first("SELECT VERSION()")
            .await?
            .ok_or_else(|| ConnectionError::Server {
                detail: "MySQL no devolvió su versión".into(),
            })
    }

    async fn list_targets(&self) -> Result<Vec<String>> {
        let mut connection = self.pool.get()?.get_conn().await?;
        Ok(connection.query("SHOW DATABASES").await?)
    }

    async fn describe(&self, target: Option<String>) -> Result<Vec<TableInfo>> {
        let mut connection = self.connection(target.as_deref()).await?;
        let columns = connection
            .query_map(
                format!(
                    "SELECT table_name, column_name, column_type, column_key = 'PRI',
                            is_nullable = 'YES'
                     FROM information_schema.columns WHERE table_schema = DATABASE()
                     ORDER BY table_name, ordinal_position LIMIT {MAX_DESCRIBED_COLUMNS}"
                ),
                |(table, name, data_type, is_primary_key, is_nullable): (_, _, _, _, _)| {
                    let column = ColumnInfo {
                        name,
                        data_type,
                        is_primary_key,
                        is_nullable,
                        reference: None,
                    };
                    (table_name(table), column)
                },
            )
            .await?;
        let mut tables = TableInfo::group(columns);
        TableInfo::add_indexes(&mut tables, read_indexes(&mut connection).await?);
        TableInfo::add_references(&mut tables, read_references(&mut connection).await?);
        Ok(tables)
    }

    async fn query(&self, request: QueryRequest) -> Result<QueryPage> {
        let text = refine_sql(&request.text, DIALECT, &request.refinement)?;
        let statement = Statement::parse(&text, DIALECT)?;
        if self.config.read_only && statement.kind == StatementKind::Write {
            return Err(ConnectionError::ReadOnly);
        }
        let offset = parse_offset(request.cursor.as_deref())?;
        let mut lease = self
            .lease(request.target.as_deref(), request.transaction)
            .await?;
        let outcome = self
            .execute(&mut lease.connection, &statement, offset)
            .await;
        let started_transaction = settle_new_transaction(&mut lease, &outcome).await?;
        self.release(lease, statement.kind).await?;
        let mut page = outcome?;
        page.started_transaction = started_transaction;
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
        let mut lease = self
            .lease(request.query.target.as_deref(), request.query.transaction)
            .await?;
        let outcome = fetch_row(&mut lease.connection, &statement, offset, &request.cells).await;
        self.release(lease, statement.kind).await?;
        outcome.map(json_document)
    }

    async fn export(
        &self,
        request: QueryRequest,
        _columns: Vec<String>,
        path: PathBuf,
    ) -> Result<ExportSummary> {
        let text = refine_sql(&request.text, DIALECT, &request.refinement)?;
        let statement = Statement::parse_read(&text, DIALECT)?;
        let mut lease = self
            .lease(request.target.as_deref(), request.transaction)
            .await?;
        set_time_limit(&mut lease.connection, EXPORT_TIMEOUT).await?;
        let outcome = export_rows(&mut lease.connection, &statement, path).await;
        set_time_limit(&mut lease.connection, QUERY_TIMEOUT).await?;
        self.release(lease, statement.kind).await?;
        outcome
    }

    async fn has_open_transaction(&self) -> bool {
        self.transaction.is_open().await
    }

    async fn end_transaction(&self, commit: bool) -> Result<()> {
        let pinned = self.transaction.turn().await.take();
        let mut connection = pinned.ok_or(ConnectionError::TransactionLost)?;
        let statement = if commit { "COMMIT" } else { "ROLLBACK" };
        Ok(connection.query_drop(statement).await?)
    }

    async fn disconnect(&self) {
        drop(self.transaction.turn().await.take());
        if let Some(pool) = self.pool.take() {
            // Un fallo al despedirse no es accionable: el socket ya se soltó.
            let _ = pool.disconnect().await;
        }
    }
}

/// Las consultas se preparan porque así el servidor rechaza varias instrucciones
/// juntas, que permitirían esquivar el modo de solo lectura. Algunas sentencias,
/// como `CREATE FUNCTION`, no se pueden preparar.
fn needs_text_protocol(error: &Error) -> bool {
    matches!(error, Error::Server(server) if server.code == UNSUPPORTED_PREPARED_STATEMENT)
}

async fn read_page<P: Protocol>(
    mut result: QueryResult<'_, '_, P>,
    statement: &Statement<'_>,
    offset: usize,
) -> Result<QueryPage> {
    let metadata = result.columns().unwrap_or_default();
    let columns = column_names(&metadata);
    let mut to_skip = statement.rows_to_skip(offset);
    let mut fetched = 0;
    let mut rows = Vec::new();
    while let Some(row) = result.next().await? {
        if to_skip > 0 {
            to_skip -= 1;
            continue;
        }
        fetched += 1;
        if rows.len() < PAGE_SIZE {
            rows.push(row_cells(row));
        }
    }
    let affected_rows = (statement.kind == StatementKind::Write).then(|| result.affected_rows());
    Ok(QueryPage {
        columns,
        rows,
        next_cursor: next_offset(offset, fetched),
        affected_rows,
        started_transaction: false,
        editable: editable_table(&metadata),
        row_ids: Vec::new(),
        ..Default::default()
    })
}

fn table_name(name: String) -> TableName {
    TableName { schema: None, name }
}

async fn read_indexes(connection: &mut Conn) -> Result<Vec<(TableName, IndexInfo)>> {
    // Un índice sobre una expresión no tiene columna.
    let query = format!(
        "SELECT table_name, index_name, COALESCE(column_name, '(expresión)'), non_unique = 0
         FROM information_schema.statistics WHERE table_schema = DATABASE()
         ORDER BY table_name, index_name, seq_in_index LIMIT {MAX_DESCRIBED_COLUMNS}"
    );
    let entries = connection.query_map(query, |(table, name, column, is_unique)| {
        let index = IndexInfo {
            name,
            columns: vec![column],
            is_unique,
        };
        (table_name(table), index)
    });
    Ok(entries.await?)
}

async fn read_references(
    connection: &mut Conn,
) -> Result<Vec<(TableName, String, ColumnReference)>> {
    // `MIN` da la única columna de cada llave que solo tiene una.
    let query = format!(
        "SELECT table_name, MIN(column_name), MIN(referenced_table_schema),
                MIN(referenced_table_name), MIN(referenced_column_name)
         FROM information_schema.key_column_usage
         WHERE table_schema = DATABASE() AND referenced_table_name IS NOT NULL
         GROUP BY table_name, constraint_name HAVING COUNT(*) = 1
         LIMIT {MAX_DESCRIBED_COLUMNS}"
    );
    let entries = connection.query_map(query, |(name, column, database, table, target)| {
        let reference = ColumnReference {
            database,
            schema: None,
            table,
            column: target,
        };
        (table_name(name), column, reference)
    });
    Ok(entries.await?)
}

async fn fetch_row(
    connection: &mut Conn,
    statement: &Statement<'_>,
    offset: usize,
    expected: &[Option<String>],
) -> Result<String> {
    let mut to_skip = statement.rows_to_skip(offset);
    let mut result = connection
        .exec_iter(statement.page_sql(offset, 1), ())
        .await?;
    while let Some(row) = result.next().await? {
        if to_skip > 0 {
            to_skip -= 1;
        } else if row_cells(row.clone()) == expected {
            return Ok(format!("{:#}", row_json(row)));
        } else {
            break;
        }
    }
    Err(ConnectionError::RowChanged)
}

fn row_json(mut row: Row) -> serde_json::Value {
    let columns = row.columns();
    let fields = columns.iter().enumerate().map(|(index, column)| {
        let value = row.take(index).unwrap_or(Value::NULL);
        let json = match value {
            Value::Int(number) => number.into(),
            Value::UInt(number) => number.into(),
            Value::Float(number) => number.into(),
            Value::Double(number) => number.into(),
            other => full_value(other).map_or(serde_json::Value::Null, |text| {
                let is_json = column.column_type() == ColumnType::MYSQL_TYPE_JSON;
                let parsed = is_json.then(|| serde_json::from_str(&text).ok()).flatten();
                parsed.unwrap_or_else(|| text.into())
            }),
        };
        (column.name_str().into_owned(), json)
    });
    serde_json::Value::Object(fields.collect())
}

async fn export_rows(
    connection: &mut Conn,
    statement: &Statement<'_>,
    path: PathBuf,
) -> Result<ExportSummary> {
    let sql = statement.page_sql(0, EXPORT_LIMIT + 1);
    let mut result = connection.exec_iter(sql, ()).await?;
    let mut csv =
        CsvFile::create(path, &column_names(&result.columns().unwrap_or_default())).await?;
    let mut rows = 0;
    let mut is_truncated = false;
    while let Some(mut row) = result.next().await? {
        if rows == EXPORT_LIMIT {
            is_truncated = true;
            break;
        }
        let cells: Vec<Option<String>> = (0..row.len())
            .map(|index| row.take(index).and_then(full_value))
            .collect();
        csv.write_row(cells.iter().map(Option::as_deref)).await?;
        rows += 1;
    }
    result.drop_result().await?;
    csv.finish().await?;
    Ok(ExportSummary {
        rows: rows as u64,
        is_truncated,
    })
}

/// `MariaDB` no conoce la variable e ignora el comentario.
async fn set_time_limit(connection: &mut Conn, limit: Duration) -> Result<()> {
    Ok(connection.query_drop(time_limit_sql(limit)).await?)
}

fn time_limit_sql(limit: Duration) -> String {
    let limit = limit.as_millis();
    format!("SET /*!50704 SESSION max_execution_time = {limit}, */ @comalli = 1")
}

fn column_names(columns: &[Column]) -> Vec<String> {
    columns
        .iter()
        .map(|column| column.name_str().into_owned())
        .collect()
}

/// Una expresión no tiene tabla de origen, y un `JOIN` tiene varias: ninguno de
/// los dos se puede editar. El alias distingue una tabla unida consigo misma.
fn editable_table(columns: &[Column]) -> Option<EditableTable> {
    let first = columns.first()?;
    let has_same_origin = |column: &Column| {
        column.schema_ref() == first.schema_ref()
            && column.table_ref() == first.table_ref()
            && column.org_table_ref() == first.org_table_ref()
            && !column.org_name_ref().is_empty()
    };
    let is_editable = !first.org_table_ref().is_empty() && columns.iter().all(has_same_origin);
    is_editable.then(|| EditableTable {
        database: first.schema_str().into_owned(),
        schema: None,
        name: first.org_table_str().into_owned(),
        columns: columns
            .iter()
            .map(|column| EditableColumn {
                name: column.org_name_str().into_owned(),
                is_primary_key: column.flags().contains(ColumnFlags::PRI_KEY_FLAG),
                is_binary: is_binary(column),
                is_json: column.column_type() == ColumnType::MYSQL_TYPE_JSON,
            })
            .collect(),
    })
}

/// Los números y fechas también declaran el juego binario, pero son texto legible.
fn is_binary(column: &Column) -> bool {
    match column.column_type() {
        ColumnType::MYSQL_TYPE_BIT | ColumnType::MYSQL_TYPE_GEOMETRY => true,
        ColumnType::MYSQL_TYPE_STRING
        | ColumnType::MYSQL_TYPE_VAR_STRING
        | ColumnType::MYSQL_TYPE_BLOB => column.character_set() == BINARY_CHARSET,
        _ => false,
    }
}

fn row_cells(mut row: Row) -> Vec<Option<String>> {
    (0..row.len())
        .map(|index| row.take(index).and_then(value_cell))
        .collect()
}

impl From<Error> for ConnectionError {
    fn from(error: Error) -> Self {
        // El driver anida el mismo prefijo en inglés en cada capa.
        let detail = error.to_string().replace("Input/output error: ", "");
        match error {
            Error::Server(server) if ACCESS_DENIED_CODES.contains(&server.code) => {
                Self::Authentication { detail }
            }
            Error::Server(_) => Self::Server { detail },
            Error::Url(_) => Self::InvalidConfig { detail },
            Error::Io(_) | Error::Driver(_) | Error::Other(_) => Self::Unreachable { detail },
        }
    }
}
