use async_trait::async_trait;
use mysql_async::prelude::{Protocol, Queryable};
use mysql_async::{
    Conn, Error, OptsBuilder, Pool, PoolConstraints, PoolOpts, QueryResult, Row, SslOpts,
};
use tokio::runtime::Handle;
use tokio::time::timeout;

use super::cell::value_cell;
use super::slot::Slot;
use super::{
    CONNECT_TIMEOUT, DatabaseDriver, IDLE_TIMEOUT, MAX_CONNECTIONS_PER_SERVER, PAGE_SIZE,
    QUERY_TIMEOUT, next_offset, parse_offset,
};
use crate::config::ConnectionConfig;
use crate::error::{ConnectionError, Result};
use crate::query::{QueryPage, QueryRequest};
use crate::schema::{ColumnInfo, TableInfo};
use crate::sql::{Statement, StatementKind};

/// `ER_DBACCESS_DENIED`, `ER_ACCESS_DENIED` y `ER_ACCESS_DENIED_NO_PASSWORD`.
const ACCESS_DENIED_CODES: [u16; 3] = [1044, 1045, 1698];

/// La conexión que falta para el máximo queda reservada para cancelar.
const MAX_POOL_SIZE: usize = MAX_CONNECTIONS_PER_SERVER - 1;
/// Una base con más columnas completa el autocompletado con las primeras.
const MAX_DESCRIBED_COLUMNS: usize = 10_000;
const UNSUPPORTED_PREPARED_STATEMENT: u16 = 1295;

pub struct MySqlDriver {
    config: ConnectionConfig,
    pool: Slot<Pool>,
}

impl MySqlDriver {
    pub fn new(config: ConnectionConfig) -> Self {
        Self {
            config,
            pool: Slot::empty(),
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
            .ip_or_hostname(&config.host)
            .tcp_port(config.port)
            .user(config.username.as_ref())
            .pass(config.password.as_ref())
            .db_name(config.database.as_ref())
            // Sin esto el driver abre un segundo socket para migrar a uno Unix.
            .prefer_socket(false)
            .ssl_opts(config.use_tls.then(SslOpts::default))
            // Las consultas del editor rara vez se repiten: guardarlas gasta RAM
            // aquí y en el servidor.
            .stmt_cache_size(0)
            .setup(self.session_setup())
            .pool_opts(pool_options))
    }

    /// El comentario ejecutable hace que `MariaDB`, que no conoce esa variable,
    /// la ignore en lugar de rechazar la conexión.
    fn session_setup(&self) -> Vec<String> {
        let limit = QUERY_TIMEOUT.as_millis();
        let mut setup = vec![format!(
            "SET /*!50704 SESSION max_execution_time = {limit}, */ @comalli = 1"
        )];
        if self.config.read_only {
            setup.push("SET SESSION TRANSACTION READ ONLY".into());
        }
        setup
    }

    async fn connection(&self, target: Option<&str>) -> Result<Conn> {
        let mut connection = self.pool.get()?.get_conn().await?;
        if let Some(database) = target.or(self.config.database.as_deref()) {
            let quoted = database.replace('`', "``");
            connection.query_drop(format!("USE `{quoted}`")).await?;
        }
        Ok(connection)
    }

    async fn execute(
        &self,
        connection: &mut Conn,
        statement: &Statement<'_>,
        offset: usize,
    ) -> Result<QueryPage> {
        let sql = statement.page_sql(offset, PAGE_SIZE + 1);
        match connection.exec_iter(&sql, ()).await {
            Ok(result) => read_page(result, statement.kind, offset).await,
            Err(error) if needs_text_protocol(&error) && !self.config.read_only => {
                read_page(connection.query_iter(sql).await?, statement.kind, offset).await
            }
            Err(error) => Err(error.into()),
        }
    }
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
                |(table, name, data_type, is_primary_key, is_nullable): (String, _, _, _, _)| {
                    let column = ColumnInfo {
                        name,
                        data_type,
                        is_primary_key,
                        is_nullable,
                    };
                    (table, column)
                },
            )
            .await?;
        Ok(TableInfo::group(columns))
    }

    async fn query(&self, request: QueryRequest) -> Result<QueryPage> {
        let statement = Statement::parse(&request.text)?;
        if self.config.read_only && statement.kind == StatementKind::Write {
            return Err(ConnectionError::ReadOnly);
        }
        let offset = parse_offset(request.cursor.as_deref())?;
        let mut connection = self.connection(request.target.as_deref()).await?;
        let mut kill_switch = KillSwitch::new(connection.id(), self.options()?);
        let outcome = self.execute(&mut connection, &statement, offset).await;
        kill_switch.disarm();
        outcome
    }

    async fn disconnect(&self) {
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
    kind: StatementKind,
    offset: usize,
) -> Result<QueryPage> {
    let columns: Vec<String> = result.columns().map_or_else(Vec::new, |columns| {
        columns.iter().map(|c| c.name_str().into_owned()).collect()
    });
    let mut to_skip = match kind {
        StatementKind::Listing => offset,
        StatementKind::Select | StatementKind::Write => 0,
    };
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
    let affected_rows = (kind == StatementKind::Write).then(|| result.affected_rows());
    Ok(QueryPage {
        columns,
        rows,
        next_cursor: next_offset(offset, fetched),
        affected_rows,
    })
}

fn row_cells(mut row: Row) -> Vec<Option<String>> {
    (0..row.len())
        .map(|index| row.take(index).and_then(value_cell))
        .collect()
}

impl From<Error> for ConnectionError {
    fn from(error: Error) -> Self {
        let detail = error.to_string();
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
