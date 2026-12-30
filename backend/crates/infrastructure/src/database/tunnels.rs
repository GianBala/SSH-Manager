use rusqlite::types::Type;
use rusqlite::{OptionalExtension, Row, params};
use sshm_application::ports::{StoreError, TunnelRepository};
use sshm_domain::tunnel::{Tunnel, TunnelDraft, TunnelId};

use super::{Database, failed};

const COLUMNS: &str = "id, name, local_port, host_id, destination";

fn read_tunnel(row: &Row) -> rusqlite::Result<Tunnel> {
    let destination: String = row.get("destination")?;
    Ok(Tunnel {
        id: row.get("id")?,
        details: TunnelDraft {
            name: row.get("name")?,
            local_port: row.get("local_port")?,
            host: row.get("host_id")?,
            destination: destination.parse().map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(4, Type::Text, Box::new(e))
            })?,
        },
    })
}

impl TunnelRepository for Database {
    fn list(&self) -> Result<Vec<Tunnel>, StoreError> {
        let connection = self.connection();
        let sql = format!("SELECT {COLUMNS} FROM tunnels ORDER BY created, rowid");
        let mut statement = connection.prepare(&sql).map_err(failed)?;
        let tunnels = statement.query_map([], read_tunnel).map_err(failed)?;
        tunnels.collect::<Result<_, _>>().map_err(failed)
    }

    fn get(&self, id: &TunnelId) -> Result<Option<Tunnel>, StoreError> {
        let sql = format!("SELECT {COLUMNS} FROM tunnels WHERE id = ?1");
        self.connection()
            .query_row(&sql, [id], read_tunnel)
            .optional()
            .map_err(failed)
    }

    fn insert(&self, d: &TunnelDraft) -> Result<Tunnel, StoreError> {
        let sql = format!(
            "INSERT INTO tunnels ({COLUMNS})
             VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4) RETURNING {COLUMNS}"
        );
        let values = params![d.name, d.local_port, d.host, d.destination.to_string()];
        self.connection()
            .query_row(&sql, values, read_tunnel)
            .map_err(failed)
    }

    fn update(&self, id: &TunnelId, d: &TunnelDraft) -> Result<bool, StoreError> {
        self.connection()
            .execute(
                "UPDATE tunnels SET name = ?2, local_port = ?3, host_id = ?4, destination = ?5
                 WHERE id = ?1",
                params![id, d.name, d.local_port, d.host, d.destination.to_string()],
            )
            .map(|changed| changed > 0)
            .map_err(failed)
    }

    fn remove(&self, id: &TunnelId) -> Result<Option<Tunnel>, StoreError> {
        let sql = format!("DELETE FROM tunnels WHERE id = ?1 RETURNING {COLUMNS}");
        self.connection()
            .query_row(&sql, [id], read_tunnel)
            .optional()
            .map_err(failed)
    }

    fn restore(&self, tunnel: &Tunnel) -> Result<(), StoreError> {
        let (sql, d) = (
            format!("INSERT INTO tunnels ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5)"),
            &tunnel.details,
        );
        let destination = d.destination.to_string();
        self.connection()
            .execute(
                &sql,
                params![tunnel.id, d.name, d.local_port, d.host, destination],
            )
            .map(|_| ())
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_changes_and_restores() {
        let db: &dyn TunnelRepository = &Database::in_memory();
        let draft = |port| TunnelDraft {
            name: "Banco".into(),
            local_port: port,
            host: "h1".into(),
            destination: "[::1]:5432".parse().unwrap(),
        };
        let saved = db.insert(&draft(5433)).unwrap();
        assert!(db.update(&saved.id, &draft(5434)).unwrap());
        assert_eq!(db.get(&saved.id).unwrap().unwrap().details, draft(5434));
        let removed = db.remove(&saved.id).unwrap().unwrap();
        assert_eq!(db.get(&saved.id).unwrap(), None);
        db.restore(&removed).unwrap();
        assert_eq!(db.list().unwrap(), [removed]);
    }
}
