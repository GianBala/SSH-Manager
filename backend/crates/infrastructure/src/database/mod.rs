//! Banco local com hosts e preferências. Senhas nunca são gravadas aqui.

mod hosts;
mod settings;
mod snippets;
mod tunnels;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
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
    // Sem chave estrangeira: excluir e desfazer um host ou snippet não pode perder a ligação.
    "CREATE TABLE snippets (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        command TEXT NOT NULL,
        created INTEGER NOT NULL DEFAULT (unixepoch())
    ) STRICT;
    CREATE TABLE tunnels (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        local_port INTEGER NOT NULL CHECK (local_port BETWEEN 1 AND 65535),
        host_id TEXT NOT NULL,
        destination TEXT NOT NULL,
        created INTEGER NOT NULL DEFAULT (unixepoch())
    ) STRICT;
    ALTER TABLE hosts ADD COLUMN snippet_id TEXT;",
    // O destino em que a senha guardada foi informada. Vazio nos hosts de versões anteriores.
    "ALTER TABLE hosts ADD COLUMN password_login TEXT;",
    // As favoritas são uma lista em JSON.
    "ALTER TABLE hosts ADD COLUMN folder TEXT NOT NULL DEFAULT '';
    ALTER TABLE hosts ADD COLUMN favorites TEXT NOT NULL DEFAULT '[]';",
    // Com uma porta no servidor, o túnel é reverso e o destino fica vazio.
    "ALTER TABLE tunnels ADD COLUMN server_port INTEGER CHECK (server_port BETWEEN 1 AND 65535);
    ALTER TABLE tunnels ADD COLUMN acknowledged INTEGER NOT NULL DEFAULT 0;",
];

pub struct Database(Mutex<Connection>);

fn failed(error: rusqlite::Error) -> StoreError {
    log::error!("banco de dados: {error}");
    StoreError(error.to_string())
}

fn version_of(connection: &Connection) -> Result<usize, StoreError> {
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(failed)?;
    Ok(version as usize)
}

/// Antes de atualizar o banco, guarda uma cópia ao lado, `dados.db.v3`, para quem precisar voltar à
/// versão anterior do aplicativo. Só a mais recente fica.
fn keep_previous(connection: &Connection, path: &Path) -> Result<(), StoreError> {
    let version = version_of(connection)?;
    if version == 0 || version >= MIGRATIONS.len() {
        return Ok(());
    }
    let beside = |end: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        PathBuf::from(name)
    };
    let not_kept = |e: std::io::Error| StoreError(e.to_string());
    let partial = beside(".parte");
    match std::fs::remove_file(&partial) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(not_kept(e)),
        _ => files::create_private(&partial, b"").map_err(not_kept)?,
    }
    connection
        .execute("VACUUM INTO ?1", [partial.to_string_lossy()])
        .map_err(failed)?;
    std::fs::rename(&partial, beside(&format!(".v{version}"))).map_err(not_kept)?;
    for older in 1..version {
        let _ = std::fs::remove_file(beside(&format!(".v{older}")));
    }
    Ok(())
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(dir) = path.parent() {
            files::app_dir(dir).map_err(|e| StoreError(e.to_string()))?;
        }
        // A pasta pode já existir, aberta a outros usuários; o arquivo não pode depender dela.
        match files::create_private(path, b"") {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => {
                return Err(StoreError(e.to_string()));
            }
            _ => {}
        }
        let connection = Connection::open(path).map_err(failed)?;
        keep_previous(&connection, path)?;
        Self::prepare(connection)
    }

    fn prepare(mut connection: Connection) -> Result<Self, StoreError> {
        let version = version_of(&connection)?;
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
    fn updates_data_from_an_older_version() {
        let connection = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..2] {
            connection.execute_batch(migration).unwrap();
        }
        connection.pragma_update(None, "user_version", 2).unwrap();
        connection
            .execute_batch("INSERT INTO hosts VALUES ('h','a','','b',22,'c',NULL,NULL,NULL,1)")
            .unwrap();
        let database = Database::prepare(connection).unwrap();
        let hosts = sshm_application::ports::HostRepository::list(&database).unwrap();
        assert_eq!(
            (hosts[0].id.as_str(), &hosts[0].details.snippet),
            ("h", &None)
        );
    }

    #[cfg(unix)]
    #[test]
    fn closes_the_data_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(0o755)).unwrap();
        drop(Database::open(&dir.path().join("dados.db")).unwrap());
        let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn keeps_a_copy_before_updating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dados.db");
        let at = |version: usize| {
            let connection = Connection::open(&path).unwrap();
            for migration in &MIGRATIONS[version_of(&connection).unwrap()..version] {
                connection.execute_batch(migration).unwrap();
            }
            connection
                .pragma_update(None, "user_version", version as u32)
                .unwrap();
            connection
        };
        let names = || {
            let entries = std::fs::read_dir(dir.path()).unwrap();
            let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name()).collect();
            names.sort();
            names
        };
        at(2)
            .execute_batch("INSERT INTO hosts VALUES ('h','a','','b',22,'c',NULL,NULL,NULL,1)")
            .unwrap();
        // De uma atualização anterior, e de uma que parou no meio.
        std::fs::write(dir.path().join("dados.db.v1"), "velha").unwrap();
        std::fs::write(dir.path().join("dados.db.parte"), "pedaço").unwrap();
        drop(Database::open(&path).unwrap());
        assert_eq!(names(), ["dados.db", "dados.db.v2"]);

        // A cópia abre como estava, na versão dela.
        let copy = Connection::open(dir.path().join("dados.db.v2")).unwrap();
        assert_eq!(version_of(&copy).unwrap(), 2);
        let name: String = copy
            .query_row("SELECT name FROM hosts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "a");
        drop(copy);

        // Abrir de novo não tem o que atualizar, e um banco novo não tem o que guardar.
        drop(Database::open(&path).unwrap());
        drop(Database::open(&dir.path().join("novo.db")).unwrap());
        assert_eq!(names(), ["dados.db", "dados.db.v2", "novo.db"]);
    }

    #[test]
    fn refuses_data_from_a_newer_version() {
        let connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(Database::prepare(connection).is_err());
    }
}
