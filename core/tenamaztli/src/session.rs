use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep_until, timeout};

use crate::driver::{CONNECT_TIMEOUT, DatabaseDriver, IDLE_TIMEOUT};
use crate::error::{ConnectionError, Result};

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
    on_idle_close: IdleCallback,
}

impl SessionRegistry {
    pub fn new(on_idle_close: IdleCallback) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::new(HashMap::new()),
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
        let replaced = self.lock().insert(id, session);
        close(replaced).await;
        Ok(info)
    }

    pub async fn ping(&self, id: &str) -> Result<f64> {
        let driver = self.touch(id).ok_or(ConnectionError::NotConnected)?;
        let latency = with_deadline(measure_latency(driver.as_ref())).await;
        if latency.is_err() {
            self.close(id).await;
        }
        latency
    }

    pub async fn close(&self, id: &str) {
        let session = self.lock().remove(id);
        close(session).await;
    }

    // No pasa por `close`: abortaría la misma tarea que lo está ejecutando.
    async fn close_idle(&self, id: String) {
        let session = self.lock().remove(&id);
        if let Some(session) = session {
            disconnect(session.driver.as_ref()).await;
            (self.on_idle_close)(id);
        }
    }

    fn touch(&self, id: &str) -> Option<Arc<dyn DatabaseDriver>> {
        let mut sessions = self.lock();
        let session = sessions.get_mut(id)?;
        session.last_used = Instant::now();
        Some(Arc::clone(&session.driver))
    }

    fn idle_deadline(&self, id: &str) -> Option<Instant> {
        let sessions = self.lock();
        sessions
            .get(id)
            .map(|session| session.last_used + IDLE_TIMEOUT)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Abre el driver, mide su latencia y lee la versión. Si algo falla, no deja
/// sockets abiertos.
pub async fn handshake(driver: &dyn DatabaseDriver) -> Result<ServerInfo> {
    let outcome = with_deadline(async {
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

async fn with_deadline<T>(operation: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(CONNECT_TIMEOUT, operation)
        .await
        .unwrap_or(Err(ConnectionError::Timeout))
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
    use std::time::Duration;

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

        assert_eq!(outcome, Err(ConnectionError::Timeout));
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
