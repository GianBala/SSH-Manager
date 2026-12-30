//! Casos de uso e portas. Conhece o domínio, mas não sabe quem implementa SSH, disco ou tela.

pub mod backup;
pub mod connections;
pub mod edits;
pub mod files;
pub mod hosts;
pub mod keys;
pub mod ports;
pub mod secrets;
pub mod snippets;
pub mod terminal_sessions;
pub mod transfers;
pub mod tunnels;

#[cfg(test)]
mod fakes;

use std::sync::{Mutex, MutexGuard, PoisonError};

/// As travas protegem só dados simples, que continuam válidos mesmo após um pânico.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Executa trabalho lento, como disco, cofre ou criptografia, sem travar as sessões abertas.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        // A tarefa nunca é cancelada, então só resta repassar o pânico.
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}
