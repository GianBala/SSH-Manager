use rusqlite::OptionalExtension;
use sshm_application::ports::{SettingsStore, StoreError};

use super::{Database, failed};

impl SettingsStore for Database {
    fn load(&self) -> Result<Option<String>, StoreError> {
        self.connection()
            .query_row("SELECT value FROM settings", [], |r| r.get(0))
            .optional()
            .map_err(failed)
    }

    fn save(&self, settings: &str) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "INSERT INTO settings (id, value) VALUES (1, ?1)
                 ON CONFLICT (id) DO UPDATE SET value = excluded.value",
                [settings],
            )
            .map(|_| ())
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_latest_settings() {
        let db = Database::in_memory();
        assert_eq!(db.load().unwrap(), None);
        db.save("{}").unwrap();
        db.save(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(db.load().unwrap().unwrap(), r#"{"theme":"dark"}"#);
    }
}
