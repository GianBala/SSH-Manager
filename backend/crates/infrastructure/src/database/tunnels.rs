use rusqlite::types::Type;
use rusqlite::{OptionalExtension, Row, params};
use sshm_application::ports::{StoreError, TunnelRepository};
use sshm_domain::tunnel::{Tunnel, TunnelDraft, TunnelId, Way};

use super::{Database, failed};

const COLUMNS: &str = "id, name, local_port, host_id, destination, server_port, acknowledged";

fn read_tunnel(row: &Row) -> rusqlite::Result<Tunnel> {
    let way = match row.get("server_port")? {
        Some(server_port) => Way::Reverse { server_port },
        None => {
            let destination: String = row.get("destination")?;
            Way::Local {
                destination: destination.parse().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(4, Type::Text, Box::new(e))
                })?,
            }
        }
    };
    Ok(Tunnel {
        id: row.get("id")?,
        details: TunnelDraft {
            name: row.get("name")?,
            local_port: row.get("local_port")?,
            host: row.get("host_id")?,
            way,
        },
        acknowledged: row.get("acknowledged")?,
    })
}

/// O destino e a porta no servidor, como ficam no banco.
fn columns_of(way: &Way) -> (String, Option<u16>) {
    match way {
        Way::Local { destination } => (destination.to_string(), None),
        Way::Reverse { server_port } => (String::new(), Some(*server_port)),
    }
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
             VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, 0) RETURNING {COLUMNS}"
        );
        let (destination, server_port) = columns_of(&d.way);
        let values = params![d.name, d.local_port, d.host, destination, server_port];
        self.connection()
            .query_row(&sql, values, read_tunnel)
            .map_err(failed)
    }

    fn update(&self, id: &TunnelId, d: &TunnelDraft) -> Result<bool, StoreError> {
        let (destination, server_port) = columns_of(&d.way);
        self.connection()
            .execute(
                "UPDATE tunnels SET name = ?2, local_port = ?3, host_id = ?4, destination = ?5,
                 server_port = ?6, acknowledged = 0 WHERE id = ?1",
                params![id, d.name, d.local_port, d.host, destination, server_port],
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

    fn acknowledge(&self, id: &TunnelId) -> Result<bool, StoreError> {
        self.connection()
            .execute("UPDATE tunnels SET acknowledged = 1 WHERE id = ?1", [id])
            .map(|changed| changed > 0)
            .map_err(failed)
    }

    fn restore(&self, tunnel: &Tunnel) -> Result<(), StoreError> {
        let sql = format!("INSERT INTO tunnels ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)");
        let d = &tunnel.details;
        let (destination, server_port) = columns_of(&d.way);
        self.connection()
            .execute(
                &sql,
                params![
                    tunnel.id,
                    d.name,
                    d.local_port,
                    d.host,
                    destination,
                    server_port,
                    tunnel.acknowledged
                ],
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
        let local = |port| TunnelDraft {
            name: "Banco".into(),
            local_port: port,
            host: "h1".into(),
            way: Way::Local {
                destination: "[::1]:5432".parse().unwrap(),
            },
        };
        let reverse = |server_port| TunnelDraft {
            way: Way::Reverse { server_port },
            ..local(3000)
        };
        for (first, second) in [(local(5433), local(5434)), (reverse(8080), reverse(8081))] {
            let saved = db.insert(&first).unwrap();
            assert_eq!((&saved.details, saved.acknowledged), (&first, false));
            assert!(db.acknowledge(&saved.id).unwrap());
            assert!(db.get(&saved.id).unwrap().unwrap().acknowledged);
            // O que foi lido valia para o túnel anterior.
            assert!(db.update(&saved.id, &second).unwrap());
            let changed = db.get(&saved.id).unwrap().unwrap();
            assert_eq!((&changed.details, changed.acknowledged), (&second, false));
            db.acknowledge(&saved.id).unwrap();
            let removed = db.remove(&saved.id).unwrap().unwrap();
            assert_eq!(db.get(&saved.id).unwrap(), None);
            assert!(!db.acknowledge(&saved.id).unwrap());
            db.restore(&removed).unwrap();
            assert_eq!(db.list().unwrap(), std::slice::from_ref(&removed));
            assert!(removed.acknowledged);
            db.remove(&removed.id).unwrap();
        }
    }
}
