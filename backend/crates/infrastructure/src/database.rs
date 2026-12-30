//! Banco local com os hosts. Senhas nunca são gravadas aqui.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension, Row, params};
use sshm_application::ports::{HostRepository, StoreError};
use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::key::KeyName;
use sshm_domain::os::Os;

use crate::files;

/// Cada item leva o banco de uma versão à seguinte. Só acrescente; nunca altere os existentes.
const MIGRATIONS: [&str; 1] = ["
    CREATE TABLE hosts (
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
    ) STRICT;
"];

const COLUMNS: &str = "id, name, group_name, address, port, user, key_name, os, last_connected";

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

fn read_host(row: &Row) -> rusqlite::Result<Host> {
    let key: Option<String> = row.get("key_name")?;
    let os: Option<String> = row.get("os")?;
    Ok(Host {
        id: row.get("id")?,
        details: HostDraft {
            name: row.get("name")?,
            group: row.get("group_name")?,
            address: row.get("address")?,
            port: row.get("port")?,
            user: row.get("user")?,
            auth: key
                .and_then(|k| KeyName::existing(&k))
                .map_or(HostAuth::Password, HostAuth::Key),
        },
        os: os.map(|name| Os::from_name(&name).unwrap_or(Os::Generic)),
        last_connected: row.get("last_connected")?,
    })
}

fn key_name(auth: &HostAuth) -> Option<&str> {
    match auth {
        HostAuth::Password => None,
        HostAuth::Key(name) => Some(name.as_str()),
    }
}

impl HostRepository for Database {
    fn list(&self) -> Result<Vec<Host>, StoreError> {
        let connection = self.connection();
        let sql = format!("SELECT {COLUMNS} FROM hosts ORDER BY created, rowid");
        let mut statement = connection.prepare(&sql).map_err(failed)?;
        let hosts = statement.query_map([], read_host).map_err(failed)?;
        hosts.collect::<Result<_, _>>().map_err(failed)
    }

    fn get(&self, id: &HostId) -> Result<Option<Host>, StoreError> {
        let sql = format!("SELECT {COLUMNS} FROM hosts WHERE id = ?1");
        self.connection()
            .query_row(&sql, [id], read_host)
            .optional()
            .map_err(failed)
    }

    fn insert(&self, d: &HostDraft) -> Result<Host, StoreError> {
        let sql = format!(
            "INSERT INTO hosts (id, name, group_name, address, port, user, key_name)
             VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6) RETURNING {COLUMNS}"
        );
        let values = params![
            d.name,
            d.group,
            d.address,
            d.port,
            d.user,
            key_name(&d.auth)
        ];
        self.connection()
            .query_row(&sql, values, read_host)
            .map_err(failed)
    }

    fn update(&self, id: &HostId, d: &HostDraft) -> Result<bool, StoreError> {
        // Outro endereço pode ser outra máquina: o sistema volta a ser identificado.
        let changed = self
            .connection()
            .execute(
                "UPDATE hosts SET os = CASE WHEN address = ?4 AND port = ?5 THEN os END,
                 name = ?2, group_name = ?3, address = ?4, port = ?5, user = ?6, key_name = ?7
                 WHERE id = ?1",
                params![
                    id,
                    d.name,
                    d.group,
                    d.address,
                    d.port,
                    d.user,
                    key_name(&d.auth)
                ],
            )
            .map_err(failed)?;
        Ok(changed > 0)
    }

    fn remove(&self, id: &HostId) -> Result<Option<Host>, StoreError> {
        let sql = format!("DELETE FROM hosts WHERE id = ?1 RETURNING {COLUMNS}");
        self.connection()
            .query_row(&sql, [id], read_host)
            .optional()
            .map_err(failed)
    }

    fn restore(&self, host: &Host) -> Result<(), StoreError> {
        let d = &host.details;
        self.connection()
            .execute(
                "INSERT INTO hosts (id, name, group_name, address, port, user, key_name, os,
                 last_connected) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    host.id,
                    d.name,
                    d.group,
                    d.address,
                    d.port,
                    d.user,
                    key_name(&d.auth),
                    host.os.map(Os::name),
                    host.last_connected
                ],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn set_os(&self, id: &HostId, os: Os) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "UPDATE hosts SET os = ?2 WHERE id = ?1",
                params![id, os.name()],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn record_connection(&self, id: &HostId) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "UPDATE hosts SET last_connected = unixepoch() WHERE id = ?1",
                [id],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn change_key(&self, old: &KeyName, new: Option<&KeyName>) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "UPDATE hosts SET key_name = ?2 WHERE key_name = ?1",
                params![old.as_str(), new.map(KeyName::as_str)],
            )
            .map(|_| ())
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> HostDraft {
        HostDraft {
            name: name.into(),
            group: "Trabalho".into(),
            address: "exemplo.com".into(),
            port: 22,
            user: "deploy".into(),
            auth: HostAuth::Key(KeyName::new("trabalho").unwrap()),
        }
    }

    fn database() -> Database {
        Database::prepare(Connection::open_in_memory().unwrap()).unwrap()
    }

    #[test]
    fn keeps_data_between_runs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nova/dados.db");
        let host = Database::open(&path).unwrap().insert(&draft("a")).unwrap();
        assert_eq!(Database::open(&path).unwrap().list().unwrap(), [host]);
    }

    #[test]
    fn updates_only_what_the_user_edits() {
        let db = database();
        let host = db.insert(&draft("a")).unwrap();
        db.set_os(&host.id, Os::Debian).unwrap();
        db.record_connection(&host.id).unwrap();
        assert!(db.update(&host.id, &draft("b")).unwrap());
        let saved = db.get(&host.id).unwrap().unwrap();
        assert_eq!(
            (saved.details.name.as_str(), saved.os),
            ("b", Some(Os::Debian))
        );
        assert!(saved.last_connected.is_some());

        let moved = HostDraft {
            address: "outro.com".into(),
            ..draft("b")
        };
        db.update(&host.id, &moved).unwrap();
        assert_eq!(db.get(&host.id).unwrap().unwrap().os, None);
        assert!(!db.update(&"nada".into(), &moved).unwrap());
    }

    #[test]
    fn removes_and_restores_the_same_host() {
        let db = database();
        let host = db.insert(&draft("a")).unwrap();
        assert_eq!(db.remove(&host.id).unwrap().as_ref(), Some(&host));
        assert_eq!(db.remove(&host.id).unwrap(), None);
        db.restore(&host).unwrap();
        assert_eq!(db.list().unwrap(), [host]);
    }

    #[test]
    fn follows_key_changes() {
        let db = database();
        let host = db.insert(&draft("a")).unwrap();
        let (old, new) = (
            KeyName::new("trabalho").unwrap(),
            KeyName::new("nova").unwrap(),
        );
        db.change_key(&old, Some(&new)).unwrap();
        let auth = |db: &Database| db.get(&host.id).unwrap().unwrap().details.auth;
        assert_eq!(auth(&db), HostAuth::Key(new.clone()));
        db.change_key(&new, None).unwrap();
        assert_eq!(auth(&db), HostAuth::Password);
    }

    #[test]
    fn refuses_data_from_a_newer_version() {
        let connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(Database::prepare(connection).is_err());
    }
}
