mod edit;
mod read;
mod refine;
mod shell;
mod structure;
mod uri;
mod write;

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use mongodb::bson::{Bson, Document, doc};
use mongodb::error::{Error, ErrorKind};
use mongodb::options::{
    ClientOptions, Credential, ServerAddress, ServerMonitoringMode, Tls, TlsOptions,
};
use mongodb::{Client, Collection};

use self::edit::{cell_update, document_text, parse_id, replacement, row_id};
use self::read::parse_read;
use self::shell::Action;
pub use self::shell::{highlight_mongo, mongo_mentions_credentials, mongo_risk, split_mongo};
pub use self::structure::collection_index_command;
pub use self::uri::mongo_uri_config;
use super::cell::text_cell;
use super::slot::Slot;
use super::{
    DatabaseDriver, EXPORT_LIMIT, EXPORT_TIMEOUT, IDLE_TIMEOUT, MAX_CONNECTIONS_PER_SERVER,
    QUERY_TIMEOUT, json_document, parse_offset,
};
use crate::config::ConnectionConfig;
use crate::csv::CsvFile;
use crate::error::{ConnectionError, Result};
use crate::query::{
    DeleteRequest, DocumentChange, ExportSummary, InsertRequest, QueryPage, QueryRequest,
    RowChange, RowDocument, RowRequest,
};
use crate::route::Route;
use crate::schema::{ColumnInfo, IndexInfo, TableInfo};
use crate::structure::{AlterRequest, TablePath, TableStructure};

const APP_NAME: &str = "Comalli";
const DEFAULT_AUTH_DATABASE: &str = "admin";
/// Menor que `CONNECT_TIMEOUT` para que el driver alcance a informar la causa
/// real en lugar de un simple tiempo agotado.
const SERVER_SELECTION_TIMEOUT: Duration = Duration::from_secs(4);
/// El driver abre un socket de monitoreo aparte del pool, y también cuenta.
const MAX_POOL_SIZE: u32 = MAX_CONNECTIONS_PER_SERVER as u32 - 1;

/// Los documentos no tienen esquema: se deduce de los primeros.
const SAMPLED_DOCUMENTS: i64 = 50;
/// Documentos con claves dinámicas podrían generar miles de columnas.
const MAX_COLUMNS: usize = 100;

/// Interna del servidor: ni `root` puede leerla.
const UNREADABLE_COLLECTION: &str = "config.system.sessions";
const UNAUTHORIZED: i32 = 13;

pub struct MongoDriver {
    config: ConnectionConfig,
    route: Route,
    client: Slot<Client>,
}

impl MongoDriver {
    pub fn new(config: ConnectionConfig, route: Route) -> Self {
        Self {
            config,
            route,
            client: Slot::empty(),
        }
    }

    fn auth_database(&self) -> &str {
        self.config
            .database
            .as_deref()
            .unwrap_or(DEFAULT_AUTH_DATABASE)
    }

    fn credential(&self) -> Option<Credential> {
        let username = self.config.username.clone()?;
        Some(
            Credential::builder()
                .username(username)
                .password(self.config.password.clone())
                .source(self.auth_database().to_owned())
                .build(),
        )
    }

    fn options(&self) -> ClientOptions {
        let address = ServerAddress::Tcp {
            host: self.route.host.clone(),
            port: Some(self.route.port),
        };
        let mut options = ClientOptions::builder()
            .hosts(vec![address])
            .app_name(APP_NAME.to_owned())
            .direct_connection(true)
            .max_pool_size(MAX_POOL_SIZE)
            .max_idle_time(IDLE_TIMEOUT)
            // El modo streaming abriría otro socket para medir el RTT.
            .server_monitoring_mode(ServerMonitoringMode::Poll)
            .connect_timeout(SERVER_SELECTION_TIMEOUT)
            .server_selection_timeout(SERVER_SELECTION_TIMEOUT)
            .build();
        options.credential = self.credential();
        options.tls = self.config.use_tls.then(|| {
            let mut tls = TlsOptions::default();
            tls.ca_file_path = self.config.ca_path.as_ref().map(PathBuf::from);
            Tls::Enabled(tls)
        });
        options
    }

    fn writable_collection(&self, target: Option<&str>) -> Result<Collection<Document>> {
        if self.config.read_only {
            return Err(ConnectionError::ReadOnly);
        }
        let (database, collection) = split_target(target)?;
        Ok(self.client.get()?.database(database).collection(collection))
    }

    /// La colección y el documento como está ahora, para cambiarlo.
    async fn current(
        &self,
        target: Option<String>,
        row_id: &str,
    ) -> Result<(Collection<Document>, Document)> {
        let collection = self.writable_collection(target.as_deref())?;
        let document = collection
            .find_one(doc! { "_id": parse_id(row_id)? })
            .await?;
        Ok((collection, document.ok_or(ConnectionError::RowChanged)?))
    }

    async fn indexes(&self, database: &str, collection: &str) -> Result<Vec<IndexInfo>> {
        let database = self.client.get()?.database(database);
        let mut cursor = database
            .collection::<Document>(collection)
            .list_indexes()
            .await?;
        let mut indexes = Vec::new();
        while cursor.advance().await? {
            let index = cursor.deserialize_current()?;
            let options = index.options.unwrap_or_default();
            indexes.push(IndexInfo {
                name: options.name.unwrap_or_default(),
                columns: index.keys.keys().cloned().collect(),
                is_unique: options.unique.unwrap_or_default(),
            });
        }
        Ok(indexes)
    }

    async fn run(&self, command: Document) -> Result<Document> {
        let client = self.client.get()?;
        Ok(client
            .database(self.auth_database())
            .run_command(command)
            .await?)
    }
}

#[async_trait]
impl DatabaseDriver for MongoDriver {
    async fn connect(&self) -> Result<()> {
        self.client.set(Client::with_options(self.options())?);
        self.ping()
            .await
            .map_err(|error| name_auth_database(error, self.auth_database()))
    }

    async fn ping(&self) -> Result<()> {
        self.run(doc! { "ping": 1 }).await.map(drop)
    }

    async fn server_version(&self) -> Result<String> {
        let build_info = self.run(doc! { "buildInfo": 1 }).await?;
        build_info
            .get_str("version")
            .map(str::to_owned)
            .map_err(|error| ConnectionError::Server {
                detail: error.to_string(),
            })
    }

    async fn list_targets(&self) -> Result<Vec<String>> {
        let client = self.client.get()?;
        let mut targets = Vec::new();
        for database in client.list_database_names().await? {
            // Un usuario limitado puede ver una base sin poder ver lo que contiene.
            let collections = match client.database(&database).list_collection_names().await {
                Err(error) if is_unauthorized(&error) => continue,
                collections => collections?,
            };
            let readable = collections
                .iter()
                .map(|name| format!("{database}.{name}"))
                .filter(|target| target != UNREADABLE_COLLECTION);
            targets.extend(readable);
        }
        targets.sort_unstable();
        Ok(targets)
    }

    async fn describe(&self, target: Option<String>) -> Result<Vec<TableInfo>> {
        let (database, collection) = split_target(target.as_deref())?;
        let mut cursor = self
            .client
            .get()?
            .database(database)
            .collection::<Document>(collection)
            .find(Document::new())
            .limit(SAMPLED_DOCUMENTS)
            .max_time(QUERY_TIMEOUT)
            .await?;
        let mut columns: Vec<ColumnInfo> = Vec::new();
        while cursor.advance().await? {
            add_fields(&mut columns, &cursor.deserialize_current()?);
        }
        Ok(vec![TableInfo {
            schema: None,
            name: collection.to_owned(),
            columns,
            indexes: self.indexes(database, collection).await?,
        }])
    }

    async fn query(&self, request: QueryRequest) -> Result<QueryPage> {
        let offset = parse_offset(request.cursor.as_deref())?;
        let (target, action) = resolve(&request)?;
        match action {
            Action::Read(read) => self.page(target, read, &request.refinement, offset).await,
            Action::Write(_) if offset > 0 || !request.refinement.is_empty() => Err(not_a_read()),
            Action::Write(write) => self.write(&target, write).await,
        }
    }

    async fn full_row(&self, request: RowRequest) -> Result<RowDocument> {
        let offset = parse_offset(request.query.cursor.as_deref())? + request.index as usize;
        let (target, read) = parse_read(&request.query)?;
        let is_editable = read.returns_whole_documents();
        let refined = read.refined(&request.query.refinement);
        let mut cursor = self
            .open(&target, refined, offset, 1, QUERY_TIMEOUT)
            .await?;
        if !cursor.advance().await? {
            return Err(ConnectionError::RowChanged);
        }
        let document = cursor.deserialize_current()?;
        let cells = request.columns.iter().map(|column| {
            let value = document.get(column)?;
            Some(bson_cell(value.clone()))
        });
        if !cells.eq(request.cells) {
            return Err(ConnectionError::RowChanged);
        }
        Ok(RowDocument {
            is_editable,
            ..json_document(document_text(document))
        })
    }

    async fn save_cells(&self, change: RowChange) -> Result<()> {
        let (collection, current) = self.current(change.target, &change.row_id).await?;
        let (filter, update) = cell_update(&current, &change.cells)?;
        let outcome = collection.update_one(filter, update).await?;
        require_match(outcome.matched_count)
    }

    async fn save_document(&self, change: DocumentChange) -> Result<()> {
        let (collection, current) = self.current(change.target, &change.row_id).await?;
        let (filter, document) = replacement(current, &change.original, &change.edited)?;
        let outcome = collection.replace_one(filter, document).await?;
        require_match(outcome.matched_count)
    }

    /// El nombre de la colección trae el de su base.
    async fn structure(&self, table: TablePath) -> Result<TableStructure> {
        self.read_structure(&format!("{}.{}", table.database, table.name))
            .await
    }

    async fn alter(&self, request: AlterRequest) -> Result<()> {
        self.run_alter(&request).await
    }

    async fn insert(&self, request: InsertRequest) -> Result<()> {
        let collection = self.writable_collection(request.target.as_deref())?;
        collection.insert_one(parse_filter(&request.text)?).await?;
        Ok(())
    }

    async fn delete(&self, request: DeleteRequest) -> Result<()> {
        let collection = self.writable_collection(request.target.as_deref())?;
        let ids: Vec<Bson> = request
            .row_ids
            .iter()
            .map(|id| parse_id(id))
            .collect::<Result<_>>()?;
        collection
            .delete_many(doc! { "_id": { "$in": ids } })
            .await?;
        Ok(())
    }

    async fn export(
        &self,
        request: QueryRequest,
        columns: Vec<String>,
        path: PathBuf,
    ) -> Result<ExportSummary> {
        let (target, read) = parse_read(&request)?;
        let refined = read.refined(&request.refinement);
        let mut cursor = self
            .open(&target, refined, 0, EXPORT_LIMIT + 1, EXPORT_TIMEOUT)
            .await?;
        let mut csv = CsvFile::create(path, &columns).await?;
        let mut rows = 0;
        while rows < EXPORT_LIMIT && cursor.advance().await? {
            let mut document = cursor.deserialize_current()?;
            let cells: Vec<Option<String>> = columns
                .iter()
                .map(|column| document.remove(column).map(bson_text))
                .collect();
            csv.write_row(cells.iter().map(Option::as_deref)).await?;
            rows += 1;
        }
        let is_truncated = rows == EXPORT_LIMIT && cursor.advance().await?;
        csv.finish().await?;
        Ok(ExportSummary {
            rows: rows as u64,
            is_truncated,
        })
    }

    async fn disconnect(&self) {
        if let Some(client) = self.client.take() {
            client.shutdown().await;
        }
    }
}

/// Nadie coincide si el documento cambió entre leerlo y escribirlo.
fn require_match(matched: u64) -> Result<()> {
    if matched == 0 {
        Err(ConnectionError::RowChanged)
    } else {
        Ok(())
    }
}

fn invalid_query(detail: impl ToString) -> ConnectionError {
    ConnectionError::InvalidQuery {
        detail: detail.to_string(),
    }
}

fn split_target(target: Option<&str>) -> Result<(&str, &str)> {
    target
        .and_then(|target| target.split_once('.'))
        .ok_or_else(|| invalid_query("elige una colección"))
}

/// Qué hacer y en qué `base.colección`. Un comando elige la colección, pero la
/// base siempre es la de la pestaña.
fn resolve(request: &QueryRequest) -> Result<(String, Action)> {
    let shell::Request { collection, action } = shell::parse_request(&request.text)?;
    let (database, selected) = split_target(request.target.as_deref())?;
    let collection = collection.as_deref().unwrap_or(selected);
    Ok((format!("{database}.{collection}"), action))
}

fn not_a_read() -> ConnectionError {
    invalid_query("solo se puede volver a leer una consulta")
}

/// Acepta JSON extendido, por ejemplo `{"_id": {"$oid": "…"}}`.
fn parse_filter(text: &str) -> Result<Document> {
    if text.trim().is_empty() {
        return Ok(Document::new());
    }
    let json: serde_json::Value = serde_json::from_str(text).map_err(invalid_query)?;
    match Bson::try_from(json).map_err(invalid_query)? {
        Bson::Document(filter) => Ok(filter),
        _ => Err(invalid_query("debe ser un objeto JSON")),
    }
}

/// Las columnas son los campos de primer nivel, en orden de aparición.
fn tabulate(documents: Vec<Document>, next_cursor: Option<String>) -> QueryPage {
    let mut columns: Vec<String> = Vec::new();
    for key in documents.iter().flat_map(Document::keys) {
        if columns.len() < MAX_COLUMNS && !columns.contains(key) {
            columns.push(key.clone());
        }
    }
    let row_ids = documents.iter().map(row_id).collect();
    let rows = documents
        .into_iter()
        .map(|mut document| {
            columns
                .iter()
                .map(|column| document.remove(column).map(bson_cell))
                .collect()
        })
        .collect();
    QueryPage {
        columns,
        rows,
        next_cursor,
        row_ids,
        ..Default::default()
    }
}

fn add_fields(columns: &mut Vec<ColumnInfo>, document: &Document) {
    for (name, value) in document {
        if columns.len() < MAX_COLUMNS && columns.iter().all(|column| column.name != *name) {
            columns.push(ColumnInfo {
                name: name.clone(),
                data_type: format!("{:?}", value.element_type()),
                is_primary_key: name == "_id",
                is_nullable: name != "_id",
                reference: None,
            });
        }
    }
}

fn bson_cell(value: Bson) -> String {
    text_cell(bson_text(value))
}

fn bson_text(value: Bson) -> String {
    match value {
        Bson::String(text) => text,
        Bson::ObjectId(id) => id.to_hex(),
        Bson::DateTime(date) => date
            .try_to_rfc3339_string()
            .unwrap_or_else(|_| date.to_string()),
        other => other.into_relaxed_extjson().to_string(),
    }
}

/// `MongoDB` responde lo mismo si falla la contraseña que si el usuario se creó en
/// otra base.
fn name_auth_database(error: ConnectionError, database: &str) -> ConnectionError {
    match error {
        ConnectionError::Authentication { detail } => ConnectionError::Authentication {
            detail: format!(
                "Se intentó entrar con la base de autenticación «{database}». Si tu usuario se \
                 creó en otra base, escríbela en ese campo. ({detail})"
            ),
        },
        other => other,
    }
}

fn is_unauthorized(error: &Error) -> bool {
    matches!(&*error.kind, ErrorKind::Command(command) if command.code == UNAUTHORIZED)
}

impl From<Error> for ConnectionError {
    fn from(error: Error) -> Self {
        let detail = error.kind.to_string();
        match &*error.kind {
            ErrorKind::Authentication { .. } => Self::Authentication { detail },
            ErrorKind::InvalidArgument { .. } | ErrorKind::InvalidTlsConfig { .. } => {
                Self::InvalidConfig { detail }
            }
            ErrorKind::Io(_)
            | ErrorKind::DnsResolve { .. }
            | ErrorKind::ServerSelection { .. }
            | ErrorKind::ConnectionPoolCleared { .. } => Self::Unreachable { detail },
            _ if is_unauthorized(&error) => Self::Server {
                detail: format!("Tu usuario de MongoDB no tiene permiso para esto. ({detail})"),
            },
            _ => Self::Server { detail },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_accepts_extended_json_and_rejects_non_objects() {
        let id = "64b7f0c2a1b2c3d4e5f60718";
        let filter = parse_filter(&format!(r#"{{"_id": {{"$oid": "{id}"}}}}"#)).unwrap();
        assert_eq!(filter.get_object_id("_id").unwrap().to_hex(), id);
        assert!(parse_filter("  ").unwrap().is_empty());
        assert!(parse_filter("[1]").is_err());
        assert!(parse_filter("{nombre: 1}").is_err());
    }

    #[test]
    fn columns_are_the_union_of_fields_and_missing_ones_stay_empty() {
        let documents = vec![
            doc! { "a": 1, "b": "x" },
            doc! { "b": Bson::Null, "c": [1, 2] },
        ];

        let page = tabulate(documents, None);

        assert_eq!(page.columns, ["a", "b", "c"]);
        assert_eq!(page.rows[0], [Some("1".into()), Some("x".into()), None]);
        assert_eq!(
            page.rows[1],
            [None, Some("null".into()), Some("[1,2]".into())]
        );
    }
}
