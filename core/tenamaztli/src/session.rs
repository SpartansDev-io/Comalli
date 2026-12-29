use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep_until, timeout};

use crate::driver::{CONNECT_TIMEOUT, DatabaseDriver, EXPORT_TIMEOUT, IDLE_TIMEOUT, QUERY_TIMEOUT};
use crate::error::{ConnectionError, Result};
use crate::query::{
    DeleteRequest, DocumentChange, ExportSummary, InsertRequest, PurgeRequest, QueryPage,
    QueryRequest, RowChange, RowDocument, RowRequest,
};
use crate::schema::TableInfo;
use crate::structure::{AlterRequest, DatabaseObject, TablePath, TableStructure};

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ServerInfo {
    pub version: String,
    pub latency_ms: f64,
}

type IdleCallback = Box<dyn Fn(String) + Send + Sync>;

struct Session {
    driver: Arc<dyn DatabaseDriver>,
    last_used: Instant,
    idle_watcher: AbortHandle,
}

/// Sesiones abiertas, por id de conexión. Cada una se cierra sola tras
/// `IDLE_TIMEOUT` sin uso.
pub struct SessionRegistry {
    sessions: Mutex<HashMap<String, Session>>,
    /// Consultas en curso; soltar o usar el emisor las cancela.
    running: Mutex<HashMap<String, oneshot::Sender<()>>>,
    on_idle_close: IdleCallback,
}

impl SessionRegistry {
    pub fn new(on_idle_close: IdleCallback) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::new(HashMap::new()),
            running: Mutex::new(HashMap::new()),
            on_idle_close,
        })
    }

    pub async fn open(
        self: &Arc<Self>,
        id: String,
        driver: Arc<dyn DatabaseDriver>,
    ) -> Result<ServerInfo> {
        let info = handshake(driver.as_ref()).await?;
        let watcher = tokio::spawn(watch_idle(Arc::downgrade(self), id.clone()));
        let session = Session {
            driver,
            last_used: Instant::now(),
            idle_watcher: watcher.abort_handle(),
        };
        let replaced = lock(&self.sessions).insert(id, session);
        close(replaced).await;
        Ok(info)
    }

    pub async fn ping(&self, id: &str) -> Result<f64> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        let latency = with_deadline(CONNECT_TIMEOUT, measure_latency(driver.as_ref())).await;
        if latency.is_err() {
            self.close(id).await;
        }
        latency
    }

    pub async fn list_targets(&self, id: &str) -> Result<Vec<String>> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        with_deadline(QUERY_TIMEOUT, driver.list_targets()).await
    }

    pub async fn describe(&self, id: &str, target: Option<String>) -> Result<Vec<TableInfo>> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        with_deadline(QUERY_TIMEOUT, driver.describe(target)).await
    }

    pub async fn has_open_transaction(&self, id: &str) -> bool {
        // Sin `touch`: preguntar no cuenta como actividad.
        let driver = lock(&self.sessions)
            .get(id)
            .map(|session| Arc::clone(&session.driver));
        match driver {
            Some(driver) => driver.has_open_transaction().await,
            None => false,
        }
    }

    pub async fn end_transaction(&self, id: &str, commit: bool) -> Result<()> {
        let driver = self.touch(id).ok_or(ConnectionError::TransactionLost)?;
        with_deadline(QUERY_TIMEOUT, driver.end_transaction(commit)).await
    }

    pub fn cancel(&self, query_id: &str) {
        drop(lock(&self.running).remove(query_id));
    }

    pub async fn query(&self, id: &str, request: QueryRequest) -> Result<QueryPage> {
        let query_id = request.id.clone();
        self.run(id, query_id, QUERY_TIMEOUT, |driver| async move {
            driver.query(request).await
        })
        .await
    }

    pub async fn full_row(&self, id: &str, request: RowRequest) -> Result<RowDocument> {
        let query_id = request.query.id.clone();
        self.run(id, query_id, QUERY_TIMEOUT, |driver| async move {
            driver.full_row(request).await
        })
        .await
    }

    pub async fn save_cells(&self, id: &str, change: RowChange) -> Result<()> {
        let change_id = change.id.clone();
        self.run(id, change_id, QUERY_TIMEOUT, |driver| async move {
            driver.save_cells(change).await
        })
        .await
    }

    pub async fn save_document(&self, id: &str, change: DocumentChange) -> Result<()> {
        let change_id = change.id.clone();
        self.run(id, change_id, QUERY_TIMEOUT, |driver| async move {
            driver.save_document(change).await
        })
        .await
    }

    pub async fn insert(&self, id: &str, request: InsertRequest) -> Result<()> {
        let request_id = request.id.clone();
        self.run(id, request_id, QUERY_TIMEOUT, |driver| async move {
            driver.insert(request).await
        })
        .await
    }

    pub async fn delete(&self, id: &str, request: DeleteRequest) -> Result<()> {
        let request_id = request.id.clone();
        self.run(id, request_id, QUERY_TIMEOUT, |driver| async move {
            driver.delete(request).await
        })
        .await
    }

    pub async fn count_keys(&self, id: &str) -> Result<u64> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        with_deadline(QUERY_TIMEOUT, driver.count_keys()).await
    }

    /// Recorrer una base enorme tarda más que una consulta.
    pub async fn purge(&self, id: &str, request: PurgeRequest) -> Result<u64> {
        let request_id = request.id.clone();
        self.run(id, request_id, EXPORT_TIMEOUT, |driver| async move {
            driver.purge(request).await
        })
        .await
    }

    pub async fn structure(&self, id: &str, table: TablePath) -> Result<TableStructure> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        with_deadline(QUERY_TIMEOUT, driver.structure(table)).await
    }

    pub async fn objects(&self, id: &str, target: Option<String>) -> Result<Vec<DatabaseObject>> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        with_deadline(QUERY_TIMEOUT, driver.objects(target)).await
    }

    pub async fn definition(
        &self,
        id: &str,
        target: Option<String>,
        object: DatabaseObject,
    ) -> Result<String> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        with_deadline(QUERY_TIMEOUT, driver.definition(target, object)).await
    }

    /// Reconstruir una tabla grande tarda más que una consulta.
    pub async fn alter(&self, id: &str, request: AlterRequest) -> Result<()> {
        let request_id = request.id.clone();
        self.run(id, request_id, EXPORT_TIMEOUT, |driver| async move {
            driver.alter(request).await
        })
        .await
    }

    pub async fn export(
        &self,
        id: &str,
        request: QueryRequest,
        columns: Vec<String>,
        path: PathBuf,
    ) -> Result<ExportSummary> {
        let query_id = request.id.clone();
        self.run(id, query_id, EXPORT_TIMEOUT, |driver| async move {
            driver.export(request, columns, path).await
        })
        .await
    }

    /// Ejecuta una operación que se puede cancelar por su `query_id`.
    async fn run<T, F: Future<Output = Result<T>>>(
        &self,
        id: &str,
        query_id: String,
        limit: Duration,
        operation: impl FnOnce(Arc<dyn DatabaseDriver>) -> F,
    ) -> Result<T> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        let (cancel, cancelled) = oneshot::channel();
        lock(&self.running).insert(query_id.clone(), cancel);
        let outcome = tokio::select! {
            outcome = with_deadline(limit, operation(driver)) => outcome,
            _ = cancelled => Err(ConnectionError::Cancelled),
        };
        lock(&self.running).remove(&query_id);
        if matches!(outcome, Err(ConnectionError::Unreachable { .. })) {
            self.close(id).await;
        }
        outcome
    }

    pub async fn close(&self, id: &str) {
        let session = lock(&self.sessions).remove(id);
        close(session).await;
    }

    // No pasa por `close`: abortaría la misma tarea que lo está ejecutando.
    async fn close_idle(&self, id: String) {
        let session = lock(&self.sessions).remove(&id);
        if let Some(session) = session {
            disconnect(session.driver.as_ref()).await;
            (self.on_idle_close)(id);
        }
    }

    fn touch(&self, id: &str) -> Option<Arc<dyn DatabaseDriver>> {
        let mut sessions = lock(&self.sessions);
        let session = sessions.get_mut(id)?;
        session.last_used = Instant::now();
        Some(Arc::clone(&session.driver))
    }

    fn idle_deadline(&self, id: &str) -> Option<Instant> {
        let sessions = lock(&self.sessions);
        sessions
            .get(id)
            .map(|session| session.last_used + IDLE_TIMEOUT)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Abre el driver, mide su latencia y lee la versión. Si algo falla, no deja
/// sockets abiertos.
pub async fn handshake(driver: &dyn DatabaseDriver) -> Result<ServerInfo> {
    let outcome = with_deadline(CONNECT_TIMEOUT, async {
        driver.connect().await?;
        let latency_ms = measure_latency(driver).await?;
        let version = driver.server_version().await?;
        Ok(ServerInfo {
            version,
            latency_ms,
        })
    })
    .await;
    if outcome.is_err() {
        disconnect(driver).await;
    }
    outcome
}

/// Un servidor colgado no debe bloquear el cierre.
pub async fn disconnect(driver: &dyn DatabaseDriver) {
    let _ = timeout(CONNECT_TIMEOUT, driver.disconnect()).await;
}

async fn measure_latency(driver: &dyn DatabaseDriver) -> Result<f64> {
    let start = Instant::now();
    driver.ping().await?;
    Ok(start.elapsed().as_secs_f64() * 1000.0)
}

async fn with_deadline<T>(
    limit: Duration,
    operation: impl Future<Output = Result<T>>,
) -> Result<T> {
    timeout(limit, operation)
        .await
        .unwrap_or(Err(ConnectionError::Timeout {
            seconds: limit.as_secs(),
        }))
}

async fn close(session: Option<Session>) {
    if let Some(session) = session {
        session.idle_watcher.abort();
        disconnect(session.driver.as_ref()).await;
    }
}

async fn watch_idle(registry: Weak<SessionRegistry>, id: String) {
    let mut deadline = Instant::now() + IDLE_TIMEOUT;
    loop {
        sleep_until(deadline).await;
        let Some(registry) = registry.upgrade() else {
            return;
        };
        match registry.idle_deadline(&id) {
            Some(next) if next > Instant::now() => deadline = next,
            Some(_) => return registry.close_idle(id).await,
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use tokio::time::sleep;

    use super::*;

    #[derive(Default)]
    struct FakeDriver {
        hangs: bool,
        disconnects: AtomicUsize,
    }

    #[async_trait]
    impl DatabaseDriver for FakeDriver {
        async fn connect(&self) -> Result<()> {
            if self.hangs {
                pending::<()>().await;
            }
            Ok(())
        }

        async fn ping(&self) -> Result<()> {
            Ok(())
        }

        async fn server_version(&self) -> Result<String> {
            Ok("1.0".into())
        }

        async fn list_targets(&self) -> Result<Vec<String>> {
            Ok(Vec::new())
        }

        async fn full_row(&self, _request: RowRequest) -> Result<RowDocument> {
            Err(ConnectionError::NotConnected)
        }

        async fn export(
            &self,
            _request: QueryRequest,
            _columns: Vec<String>,
            _path: PathBuf,
        ) -> Result<ExportSummary> {
            Err(ConnectionError::Cancelled)
        }

        async fn describe(&self, _target: Option<String>) -> Result<Vec<TableInfo>> {
            Ok(Vec::new())
        }

        async fn query(&self, request: QueryRequest) -> Result<QueryPage> {
            if request.text == "lenta" {
                pending::<()>().await;
            }
            Err(ConnectionError::Unreachable {
                detail: "socket roto".into(),
            })
        }

        async fn disconnect(&self) {
            self.disconnects.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl FakeDriver {
        fn disconnects(&self) -> usize {
            self.disconnects.load(Ordering::SeqCst)
        }
    }

    fn registry_with_log() -> (Arc<SessionRegistry>, Arc<Mutex<Vec<String>>>) {
        let closed = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&closed);
        let registry = SessionRegistry::new(Box::new(move |id| log.lock().unwrap().push(id)));
        (registry, closed)
    }

    #[tokio::test(start_paused = true)]
    async fn hung_server_times_out_after_five_seconds() {
        let (registry, _) = registry_with_log();
        let driver = Arc::new(FakeDriver {
            hangs: true,
            ..Default::default()
        });
        let start = Instant::now();

        let outcome = registry.open("a".into(), driver.clone()).await;

        assert_eq!(outcome, Err(ConnectionError::Timeout { seconds: 5 }));
        assert_eq!(start.elapsed().as_secs(), 5);
        assert_eq!(driver.disconnects(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn idle_session_closes_after_five_minutes_and_notifies() {
        let (registry, closed) = registry_with_log();
        let driver = Arc::new(FakeDriver::default());
        registry.open("a".into(), driver.clone()).await.unwrap();

        sleep(Duration::from_secs(299)).await;
        assert_eq!(driver.disconnects(), 0);
        sleep(Duration::from_secs(2)).await;

        assert_eq!(driver.disconnects(), 1);
        assert_eq!(*closed.lock().unwrap(), ["a"]);
        assert_eq!(registry.ping("a").await, Err(ConnectionError::NotConnected));
    }

    #[tokio::test(start_paused = true)]
    async fn activity_postpones_the_idle_close() {
        let (registry, _) = registry_with_log();
        let driver = Arc::new(FakeDriver::default());
        registry.open("a".into(), driver.clone()).await.unwrap();

        sleep(Duration::from_secs(200)).await;
        registry.ping("a").await.unwrap();
        sleep(Duration::from_secs(200)).await;
        assert_eq!(driver.disconnects(), 0);
        sleep(Duration::from_secs(101)).await;

        assert_eq!(driver.disconnects(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn reopening_replaces_the_previous_session() {
        let (registry, closed) = registry_with_log();
        let first = Arc::new(FakeDriver::default());
        let second = Arc::new(FakeDriver::default());

        registry.open("a".into(), first.clone()).await.unwrap();
        registry.open("a".into(), second.clone()).await.unwrap();

        assert_eq!((first.disconnects(), second.disconnects()), (1, 0));
        assert!(closed.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn losing_the_server_during_a_query_closes_the_session() {
        let (registry, _) = registry_with_log();
        let driver = Arc::new(FakeDriver::default());
        registry.open("a".into(), driver.clone()).await.unwrap();

        let request = QueryRequest::default();
        registry.query("a", request).await.unwrap_err();

        assert_eq!(driver.disconnects(), 1);
        assert_eq!(registry.ping("a").await, Err(ConnectionError::NotConnected));
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_stops_the_query_but_keeps_the_session() {
        let (registry, _) = registry_with_log();
        let driver = Arc::new(FakeDriver::default());
        registry.open("a".into(), driver.clone()).await.unwrap();
        let request = QueryRequest {
            id: "q1".into(),
            text: "lenta".into(),
            ..Default::default()
        };

        let (outcome, ()) = tokio::join!(registry.query("a", request), async {
            sleep(Duration::from_secs(1)).await;
            registry.cancel("q1");
        });

        assert_eq!(outcome, Err(ConnectionError::Cancelled));
        assert!(registry.ping("a").await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn manual_close_does_not_notify_as_idle() {
        let (registry, closed) = registry_with_log();
        let driver = Arc::new(FakeDriver::default());
        registry.open("a".into(), driver.clone()).await.unwrap();

        registry.close("a").await;
        sleep(Duration::from_secs(600)).await;

        assert_eq!(driver.disconnects(), 1);
        assert!(closed.lock().unwrap().is_empty());
    }
}
