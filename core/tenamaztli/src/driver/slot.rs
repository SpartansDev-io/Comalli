use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::error::{ConnectionError, Result};

/// Guarda el cliente abierto de un driver. `T` es un handle barato de clonar,
/// así que el candado nunca se retiene durante una operación de red.
pub struct Slot<T>(Mutex<Option<T>>);

impl<T: Clone> Slot<T> {
    pub fn empty() -> Self {
        Self(Mutex::new(None))
    }

    pub fn set(&self, client: T) {
        *self.lock() = Some(client);
    }

    pub fn get(&self) -> Result<T> {
        self.lock().clone().ok_or(ConnectionError::NotConnected)
    }

    pub fn take(&self) -> Option<T> {
        self.lock().take()
    }

    fn lock(&self) -> MutexGuard<'_, Option<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
