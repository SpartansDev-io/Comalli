mod create;
mod document;
mod edit;
mod purge;

use std::collections::BTreeSet;
use std::path::PathBuf;

use async_trait::async_trait;
use redis::aio::MultiplexedConnection;
use redis::{
    AsyncConnectionConfig, Client, ConnectionAddr, ErrorKind, InfoDict, IntoConnectionInfo,
    RedisConnectionInfo, RedisError, TlsCertificates,
};

use self::document::KeyDocument;
use super::cell::bytes_cell;
use super::slot::Slot;
use super::{CONNECT_TIMEOUT, DatabaseDriver, PAGE_SIZE, unsupported};
use crate::config::ConnectionConfig;
use crate::error::{ConnectionError, Result};
use crate::query::{
    CellFilter, DeleteRequest, DocumentChange, DocumentFormat, ExportSummary, FilterOperator,
    InsertRequest, PurgeRequest, QueryPage, QueryRequest, Refinement, RowChange, RowDocument,
    RowRequest,
};
use crate::route::Route;
use crate::schema::TableInfo;

const FIRST_CURSOR: &str = "0";
/// Un patrón con pocas coincidencias devuelve muchos lotes vacíos; este tope
/// evita recorrer millones de keys en una sola página.
const MAX_SCANS_PER_PAGE: usize = 50;
const PREVIEW_BYTES: usize = 200;
const NO_EXPIRATION: i64 = -1;

#[derive(Clone, Copy)]
enum KeyColumn {
    Name,
    Kind,
    Expiration,
    Value,
}

const COLUMNS: [(&str, KeyColumn); 4] = [
    ("Key", KeyColumn::Name),
    ("Tipo", KeyColumn::Kind),
    ("TTL", KeyColumn::Expiration),
    ("Valor", KeyColumn::Value),
];

/// Usa un solo socket: el cliente multiplexa todos los comandos sobre él.
pub struct RedisDriver {
    config: ConnectionConfig,
    route: Route,
    connection: Slot<MultiplexedConnection>,
}

impl RedisDriver {
    pub fn new(config: ConnectionConfig, route: Route) -> Self {
        Self {
            config,
            route,
            connection: Slot::empty(),
        }
    }

    fn address(&self) -> ConnectionAddr {
        let host = self.route.host.clone();
        let port = self.route.port;
        if self.config.use_tls {
            ConnectionAddr::TcpTls {
                host,
                port,
                insecure: false,
                tls_params: None,
            }
        } else {
            ConnectionAddr::Tcp(host, port)
        }
    }

    fn database_index(&self) -> Result<i64> {
        let Some(database) = &self.config.database else {
            return Ok(0);
        };
        database
            .parse()
            .map_err(|_| ConnectionError::InvalidConfig {
                detail: "la base de datos de Redis debe ser un número".into(),
            })
    }

    fn client(&self) -> Result<Client> {
        let mut settings = RedisConnectionInfo::default().set_db(self.database_index()?);
        if let Some(username) = &self.config.username {
            settings = settings.set_username(username);
        }
        if let Some(password) = &self.config.password {
            settings = settings.set_password(password);
        }
        let connection_info = self
            .address()
            .into_connection_info()?
            .set_redis_settings(settings);
        let Some(ca_path) = self.config.ca_path.as_ref().filter(|_| self.config.use_tls) else {
            return Ok(Client::open(connection_info)?);
        };
        let root_cert = std::fs::read(ca_path).map_err(|error| ConnectionError::InvalidConfig {
            detail: format!("no se pudo leer {ca_path}: {error}"),
        })?;
        let certificates = TlsCertificates {
            client_tls: None,
            root_cert: Some(root_cert),
        };
        Ok(Client::build_with_tls(connection_info, certificates)?)
    }

    async fn open(&self) -> Result<MultiplexedConnection> {
        let config = AsyncConnectionConfig::new()
            .set_connection_timeout(Some(CONNECT_TIMEOUT))
            .set_response_timeout(Some(CONNECT_TIMEOUT));
        let client = self.client()?;
        Ok(client
            .get_multiplexed_async_connection_with_config(&config)
            .await?)
    }

    /// Un segundo socket, solo mientras se guarda: la transacción de Redis
    /// abarca todo lo que pase por su conexión.
    async fn exclusive_connection(&self) -> Result<MultiplexedConnection> {
        if self.config.read_only {
            return Err(ConnectionError::ReadOnly);
        }
        self.connection.get()?;
        self.open().await
    }
}

#[async_trait]
impl DatabaseDriver for RedisDriver {
    async fn connect(&self) -> Result<()> {
        self.connection.set(self.open().await?);
        self.ping().await
    }

    async fn ping(&self) -> Result<()> {
        let mut connection = self.connection.get()?;
        Ok(redis::cmd("PING").exec_async(&mut connection).await?)
    }

    async fn server_version(&self) -> Result<String> {
        let mut connection = self.connection.get()?;
        let info: InfoDict = redis::cmd("INFO")
            .arg("server")
            .query_async(&mut connection)
            .await?;
        info.get("redis_version")
            .ok_or_else(|| ConnectionError::Server {
                detail: "Redis no devolvió su versión".into(),
            })
    }

    /// Los grupos de keys, como `sesion:*`. La base se elige en la configuración.
    async fn list_targets(&self) -> Result<Vec<String>> {
        read_namespaces(&mut self.connection.get()?).await
    }

    async fn insert(&self, request: InsertRequest) -> Result<()> {
        create::create_key(&mut self.exclusive_connection().await?, &request.text).await
    }

    async fn delete(&self, request: DeleteRequest) -> Result<()> {
        if self.config.read_only {
            return Err(ConnectionError::ReadOnly);
        }
        let keys: Vec<Key> = request
            .row_ids
            .iter()
            .map(|id| edit::parse_id(id))
            .collect::<Result<_>>()?;
        let mut command = redis::cmd("UNLINK");
        Ok(command
            .arg(keys)
            .exec_async(&mut self.connection.get()?)
            .await?)
    }

    async fn count_keys(&self) -> Result<u64> {
        purge::count_keys(&mut self.connection.get()?).await
    }

    async fn purge(&self, request: PurgeRequest) -> Result<u64> {
        if self.config.read_only {
            return Err(ConnectionError::ReadOnly);
        }
        let mut connection = self.connection.get()?;
        match request.pattern {
            Some(pattern) => purge::delete_matching(&mut connection, &pattern).await,
            None => purge::flush_database(&mut connection).await,
        }
    }

    async fn full_row(&self, request: RowRequest) -> Result<RowDocument> {
        let key = edit::parse_id(&request.row_id)?;
        let document = KeyDocument::read(&mut self.connection.get()?, &key).await?;
        Ok(RowDocument {
            text: document.text(),
            format: if document.is_json() {
                DocumentFormat::Json
            } else {
                DocumentFormat::PlainText
            },
            is_editable: document.is_editable(),
        })
    }

    async fn save_cells(&self, change: RowChange) -> Result<()> {
        edit::save_cells(&mut self.exclusive_connection().await?, &change).await
    }

    async fn save_document(&self, change: DocumentChange) -> Result<()> {
        edit::save_document(&mut self.exclusive_connection().await?, &change).await
    }

    async fn export(
        &self,
        _request: QueryRequest,
        _columns: Vec<String>,
        _path: PathBuf,
    ) -> Result<ExportSummary> {
        Err(unsupported())
    }

    async fn describe(&self, _target: Option<String>) -> Result<Vec<TableInfo>> {
        Ok(Vec::new())
    }

    async fn query(&self, request: QueryRequest) -> Result<QueryPage> {
        let mut connection = self.connection.get()?;
        let pattern = request.text.trim();
        let pattern = if pattern.is_empty() { "*" } else { pattern };
        let kind = kind_filter(&request.refinement)?;
        let cursor = request.cursor.unwrap_or_else(|| FIRST_CURSOR.into());
        let (next_cursor, keys) = scan(&mut connection, pattern, kind, cursor).await?;
        let row_ids = keys.iter().map(edit::row_id).collect();
        let rows = describe(&mut connection, keys).await?;
        Ok(QueryPage {
            columns: COLUMNS.map(|(name, _)| name.to_owned()).to_vec(),
            rows,
            next_cursor,
            row_ids,
            ..Default::default()
        })
    }

    async fn disconnect(&self) {
        // El socket se cierra al soltar el último handle.
        drop(self.connection.take());
    }
}

type Key = Vec<u8>;

const NAMESPACE_SCAN_COUNT: usize = 1_000;
const MAX_NAMESPACE_SCANS: usize = 20;
const MAX_NAMESPACES: usize = 500;

/// Junta lotes de `SCAN` hasta llenar una página. No se puede cortar un lote sin
/// perder keys, así que la página puede pasarse un poco del tamaño normal.
async fn scan(
    connection: &mut MultiplexedConnection,
    pattern: &str,
    kind: Option<&str>,
    mut cursor: String,
) -> Result<(Option<String>, Vec<Key>)> {
    let mut keys = Vec::new();
    for _ in 0..MAX_SCANS_PER_PAGE {
        let mut command = redis::cmd("SCAN");
        command.arg(&cursor).arg("MATCH").arg(pattern);
        command.arg("COUNT").arg(PAGE_SIZE);
        if let Some(kind) = kind {
            command.arg("TYPE").arg(kind);
        }
        let (next, batch): (String, Vec<Key>) = command.query_async(connection).await?;
        keys.extend(batch);
        cursor = next;
        if cursor == FIRST_CURSOR || keys.len() >= PAGE_SIZE {
            break;
        }
    }
    // `SCAN` puede repetir keys.
    keys.sort_unstable();
    keys.dedup();
    Ok(((cursor != FIRST_CURSOR).then_some(cursor), keys))
}

/// Redis solo sabe filtrar por el nombre, que va en el patrón, y por el tipo.
fn kind_filter(refinement: &Refinement) -> Result<Option<&str>> {
    match (refinement.filters.as_slice(), &refinement.sort) {
        ([], None) => Ok(None),
        (
            [
                CellFilter {
                    column,
                    operator: FilterOperator::Equals,
                    value: Some(kind),
                },
            ],
            None,
        ) if column == "Tipo" => Ok(Some(kind)),
        _ => Err(ConnectionError::InvalidQuery {
            detail: "en Redis solo se puede filtrar por un tipo".into(),
        }),
    }
}

/// Lo que va antes del primer `:` de cada key, como patrón. Solo mira una parte
/// de una base enorme.
async fn read_namespaces(connection: &mut MultiplexedConnection) -> Result<Vec<String>> {
    let mut cursor = String::from(FIRST_CURSOR);
    let mut namespaces = BTreeSet::new();
    for _ in 0..MAX_NAMESPACE_SCANS {
        let (next, keys): (String, Vec<Key>) = redis::cmd("SCAN")
            .arg(&cursor)
            .arg("COUNT")
            .arg(NAMESPACE_SCAN_COUNT)
            .query_async(connection)
            .await?;
        namespaces.extend(keys.iter().filter_map(namespace_pattern));
        cursor = next;
        if cursor == FIRST_CURSOR || namespaces.len() >= MAX_NAMESPACES {
            break;
        }
    }
    Ok(namespaces.into_iter().take(MAX_NAMESPACES).collect())
}

fn namespace_pattern(key: &Key) -> Option<String> {
    let (name, _) = std::str::from_utf8(key).ok()?.split_once(':')?;
    let mut pattern = String::new();
    for c in name.chars() {
        if ['*', '?', '[', ']', '\\'].contains(&c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    Some(pattern + ":*")
}

async fn describe(
    connection: &mut MultiplexedConnection,
    keys: Vec<Key>,
) -> Result<Vec<Vec<Option<String>>>> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut metadata = redis::pipe();
    for key in &keys {
        metadata.cmd("TYPE").arg(key).cmd("PTTL").arg(key);
    }
    let metadata: Vec<(String, i64)> = pairs(metadata.query_async(connection).await?);

    let mut previews = redis::pipe();
    for (key, (kind, _)) in keys.iter().zip(&metadata) {
        add_preview(&mut previews, kind, key);
    }
    // Una key puede expirar o cambiar de tipo entre los dos pasos; ese error no
    // debe tirar la página completa.
    previews.ignore_errors();
    let previews: Vec<redis::RedisResult<redis::Value>> = previews.query_async(connection).await?;

    Ok(keys
        .into_iter()
        .zip(metadata)
        .zip(previews)
        .map(|((key, (kind, ttl)), preview)| {
            vec![
                Some(bytes_cell(key)),
                Some(kind),
                Some(ttl_cell(ttl)),
                preview.ok().and_then(preview_cell),
            ]
        })
        .collect())
}

fn pairs(replies: Vec<redis::Value>) -> Vec<(String, i64)> {
    replies
        .as_chunks()
        .0
        .iter()
        .map(|[kind, ttl]| {
            let kind = redis::from_redis_value_ref(kind).unwrap_or_default();
            let ttl = redis::from_redis_value_ref(ttl).unwrap_or(NO_EXPIRATION);
            (kind, ttl)
        })
        .collect()
}

fn add_preview(pipeline: &mut redis::Pipeline, kind: &str, key: &Key) {
    let size_command = match kind {
        "hash" => "HLEN",
        "list" => "LLEN",
        "set" => "SCARD",
        "zset" => "ZCARD",
        "stream" => "XLEN",
        "string" => {
            pipeline.cmd("GETRANGE").arg(key).arg(0).arg(PREVIEW_BYTES);
            return;
        }
        _ => "TYPE",
    };
    pipeline.cmd(size_command).arg(key);
}

fn preview_cell(value: redis::Value) -> Option<String> {
    match value {
        redis::Value::Int(count) => Some(format!("{count} elementos")),
        redis::Value::BulkString(bytes) => Some(text_preview(bytes)),
        _ => None,
    }
}

/// Los puntos suspensivos avisan de que falta el resto. El corte puede caer a la
/// mitad de un carácter.
fn text_preview(mut bytes: Vec<u8>) -> String {
    if bytes.len() <= PREVIEW_BYTES {
        return bytes_cell(bytes);
    }
    bytes.truncate(PREVIEW_BYTES);
    if let Err(error) = std::str::from_utf8(&bytes)
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    bytes_cell(bytes) + "…"
}

fn ttl_cell(milliseconds: i64) -> String {
    if milliseconds == NO_EXPIRATION {
        "sin expiración".into()
    } else {
        format!("{} s", milliseconds.max(0) / 1000)
    }
}

impl From<RedisError> for ConnectionError {
    fn from(error: RedisError) -> Self {
        let detail = error.to_string();
        match error.kind() {
            ErrorKind::AuthenticationFailed => Self::Authentication { detail },
            ErrorKind::InvalidClientConfig => Self::InvalidConfig { detail },
            ErrorKind::Io => Self::Unreachable { detail },
            _ => Self::Server { detail },
        }
    }
}
