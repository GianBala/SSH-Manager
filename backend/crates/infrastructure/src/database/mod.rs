//! Banco local com hosts e preferências. Senhas nunca são gravadas aqui.

mod hosts;
mod settings;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;
use sshm_application::ports::StoreError;

use crate::files;

/// Cada item leva o banco de uma versão à seguinte. Só acrescente; nunca altere os existentes.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE hosts (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        group_name TEXT NOT NULL,
        address TEXT NOT NULL,
        port INTEGER NOT NULL CHECK (port BETWEEN 0 AND 65535),
        user TEXT NOT NULL,
        key_name TEXT,
        os TEXT,
        last_connected INTEGER,
        created INTEGER NOT NULL DEFAULT (unixepoch())
    ) STRICT;",
    "CREATE TABLE settings (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        value TEXT NOT NULL
    ) STRICT;",
];

pub struct Database(Mutex<Connection>);

fn failed(error: rusqlite::Error) -> StoreError {
    StoreError(error.to_string())
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(dir) = path.parent() {
            files::private_dir(dir).map_err(|e| StoreError(e.to_string()))?;
        }
        Self::prepare(Connection::open(path).map_err(failed)?)
    }

    fn prepare(mut connection: Connection) -> Result<Self, StoreError> {
        let version: u32 = connection
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(failed)?;
        let version = version as usize;
        if version > MIGRATIONS.len() {
            return Err(StoreError(
                "os dados foram criados por uma versão mais nova do aplicativo".into(),
            ));
        }
        let transaction = connection.transaction().map_err(failed)?;
        for migration in &MIGRATIONS[version..] {
            transaction.execute_batch(migration).map_err(failed)?;
        }
        transaction
            .pragma_update(None, "user_version", MIGRATIONS.len() as u32)
            .map_err(failed)?;
        transaction.commit().map_err(failed)?;
        Ok(Self(Mutex::new(connection)))
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
impl Database {
    fn in_memory() -> Self {
        Self::prepare(Connection::open_in_memory().unwrap()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_data_from_a_newer_version() {
        let connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(Database::prepare(connection).is_err());
    }
}
