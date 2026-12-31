use rusqlite::{OptionalExtension, Row, params};
use sshm_application::ports::{HostRepository, StoreError};
use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::key::KeyName;
use sshm_domain::os::Os;

use super::{Database, failed};

const COLUMNS: &str = "id, name, group_name, address, port, user, key_name, os, last_connected, \
     snippet_id, folder, favorites";

fn read_host(row: &Row) -> rusqlite::Result<Host> {
    let key: Option<String> = row.get("key_name")?;
    let os: Option<String> = row.get("os")?;
    let favorites: String = row.get("favorites")?;
    Ok(Host {
        id: row.get("id")?,
        details: HostDraft {
            name: row.get("name")?,
            group: row.get("group_name")?,
            address: row.get("address")?,
            port: row.get("port")?,
            user: row.get("user")?,
            snippet: row.get("snippet_id")?,
            folder: row.get("folder")?,
            auth: key
                .and_then(|k| KeyName::existing(&k))
                .map_or(HostAuth::Password, HostAuth::Key),
        },
        os: os.map(|name| Os::from_name(&name).unwrap_or(Os::Generic)),
        last_connected: row.get("last_connected")?,
        favorites: serde_json::from_str(&favorites).unwrap_or_default(),
    })
}

fn key_name(auth: &HostAuth) -> Option<&str> {
    match auth {
        HostAuth::Password => None,
        HostAuth::Key(name) => Some(name.as_str()),
    }
}

fn as_json(folders: &[String]) -> String {
    serde_json::Value::from(folders).to_string()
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
            "INSERT INTO hosts (id, name, group_name, address, port, user, key_name, snippet_id,
             folder) VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING {COLUMNS}"
        );
        let values = params![
            d.name,
            d.group,
            d.address,
            d.port,
            d.user,
            key_name(&d.auth),
            d.snippet,
            d.folder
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
                 name = ?2, group_name = ?3, address = ?4, port = ?5, user = ?6, key_name = ?7,
                 snippet_id = ?8, folder = ?9 WHERE id = ?1",
                params![
                    id,
                    d.name,
                    d.group,
                    d.address,
                    d.port,
                    d.user,
                    key_name(&d.auth),
                    d.snippet,
                    d.folder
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
                 last_connected, snippet_id, folder, favorites)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    host.id,
                    d.name,
                    d.group,
                    d.address,
                    d.port,
                    d.user,
                    key_name(&d.auth),
                    host.os.map(Os::name),
                    host.last_connected,
                    d.snippet,
                    d.folder,
                    as_json(&host.favorites)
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

    fn password_login(&self, id: &HostId) -> Result<Option<String>, StoreError> {
        let sql = "SELECT password_login FROM hosts WHERE id = ?1";
        let found = self
            .connection()
            .query_row(sql, [id], |row| row.get(0))
            .optional();
        Ok(found.map_err(failed)?.flatten())
    }

    fn set_password_login(&self, id: &HostId, login: &str) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "UPDATE hosts SET password_login = ?2 WHERE id = ?1",
                params![id, login],
            )
            .map(|_| ())
            .map_err(failed)
    }

    fn set_favorites(&self, id: &HostId, folders: &[String]) -> Result<bool, StoreError> {
        let changed = self
            .connection()
            .execute(
                "UPDATE hosts SET favorites = ?2 WHERE id = ?1",
                params![id, as_json(folders)],
            )
            .map_err(failed)?;
        Ok(changed > 0)
    }

    fn set_key(&self, id: &HostId, key: &KeyName) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "UPDATE hosts SET key_name = ?2 WHERE id = ?1",
                params![id, key.as_str()],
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
            snippet: Some("s1".into()),
            folder: "/var/www".into(),
        }
    }

    fn database() -> Database {
        Database::in_memory()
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
        let id = db.insert(&draft("a")).unwrap().id;
        // Nomes de pasta do Linux aceitam quase tudo.
        let folders = ["/etc".to_owned(), "/a \"b\"\n'c'".to_owned()];
        assert!(db.set_favorites(&id, &folders).unwrap());
        // Editar o cadastro não mexe nas favoritas.
        db.update(&id, &draft("a")).unwrap();
        let host = db.get(&id).unwrap().unwrap();
        assert_eq!(host.favorites, folders);
        assert!(!db.set_favorites(&"nada".into(), &folders).unwrap());
        assert_eq!(db.remove(&host.id).unwrap().as_ref(), Some(&host));
        assert_eq!(db.remove(&host.id).unwrap(), None);
        db.restore(&host).unwrap();
        assert_eq!(db.list().unwrap(), [host]);
    }

    #[test]
    fn remembers_where_the_password_applies() {
        let db = database();
        let id = db.insert(&draft("a")).unwrap().id;
        assert_eq!(db.password_login(&id).unwrap(), None);
        db.set_password_login(&id, "deploy@exemplo.com:22").unwrap();
        db.update(&id, &draft("b")).unwrap();
        let login = db.password_login(&id).unwrap();
        assert_eq!(login.as_deref(), Some("deploy@exemplo.com:22"));
        assert_eq!(db.password_login(&"nada".into()).unwrap(), None);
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
}
