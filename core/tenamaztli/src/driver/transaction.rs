use std::sync::Arc;
use std::time::Duration;

use mysql_async::Conn;
use tokio::sync::{Mutex, MutexGuard};
use tokio::task::AbortHandle;
use tokio::time::sleep;

/// Una transacción olvidada bloquea filas para todos los demás.
pub const TRANSACTION_TIMEOUT: Duration = Duration::from_mins(2);

struct Pinned {
    connection: Conn,
    expiry: AbortHandle,
}

/// Conexión con una transacción abierta. Mientras exista, todas las consultas
/// pasan por ella; al soltarla, el pool la reinicia y el servidor deshace.
#[derive(Default)]
pub struct TransactionSlot {
    pinned: Arc<Mutex<Option<Pinned>>>,
}

/// Turno exclusivo sobre la transacción abierta.
pub struct TransactionTurn<'a> {
    slot: &'a TransactionSlot,
    guard: MutexGuard<'a, Option<Pinned>>,
}

impl TransactionSlot {
    pub async fn turn(&self) -> TransactionTurn<'_> {
        TransactionTurn {
            slot: self,
            guard: self.pinned.lock().await,
        }
    }

    pub async fn is_open(&self) -> bool {
        self.pinned.lock().await.is_some()
    }
}

impl TransactionTurn<'_> {
    /// Quien la toma debe devolverla con `keep`; si no, se deshace.
    pub fn take(&mut self) -> Option<Conn> {
        let pinned = self.guard.take()?;
        pinned.expiry.abort();
        Some(pinned.connection)
    }

    pub fn keep(&mut self, connection: Conn) {
        let pinned = Arc::clone(&self.slot.pinned);
        let expiry = tokio::spawn(async move {
            sleep(TRANSACTION_TIMEOUT).await;
            drop(pinned.lock().await.take());
        });
        *self.guard = Some(Pinned {
            connection,
            expiry: expiry.abort_handle(),
        });
    }
}

#[uniffi::export]
pub fn transaction_timeout_seconds() -> u64 {
    TRANSACTION_TIMEOUT.as_secs()
}
