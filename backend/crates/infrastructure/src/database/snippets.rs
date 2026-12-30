use rusqlite::{OptionalExtension, Row, params};
use sshm_application::ports::{SnippetRepository, StoreError};
use sshm_domain::snippet::{Snippet, SnippetDraft, SnippetId};

use super::{Database, failed};

fn read_snippet(row: &Row) -> rusqlite::Result<Snippet> {
    Ok(Snippet {
        id: row.get("id")?,
        details: SnippetDraft {
            name: row.get("name")?,
            command: row.get("command")?,
        },
    })
}

impl SnippetRepository for Database {
    fn list(&self) -> Result<Vec<Snippet>, StoreError> {
        let connection = self.connection();
        let mut statement = connection
            .prepare("SELECT id, name, command FROM snippets ORDER BY created, rowid")
            .map_err(failed)?;
        let snippets = statement.query_map([], read_snippet).map_err(failed)?;
        snippets.collect::<Result<_, _>>().map_err(failed)
    }

    fn insert(&self, details: &SnippetDraft) -> Result<Snippet, StoreError> {
        self.connection()
            .query_row(
                "INSERT INTO snippets (id, name, command) VALUES (lower(hex(randomblob(16))), ?1, ?2)
                 RETURNING id, name, command",
                params![details.name, details.command],
                read_snippet,
            )
            .map_err(failed)
    }

    fn update(&self, id: &SnippetId, details: &SnippetDraft) -> Result<bool, StoreError> {
        self.connection()
            .execute(
                "UPDATE snippets SET name = ?2, command = ?3 WHERE id = ?1",
                params![id, details.name, details.command],
            )
            .map(|changed| changed > 0)
            .map_err(failed)
    }

    fn remove(&self, id: &SnippetId) -> Result<Option<Snippet>, StoreError> {
        self.connection()
            .query_row(
                "DELETE FROM snippets WHERE id = ?1 RETURNING id, name, command",
                [id],
                read_snippet,
            )
            .optional()
            .map_err(failed)
    }

    fn restore(&self, snippet: &Snippet) -> Result<(), StoreError> {
        self.connection()
            .execute(
                "INSERT INTO snippets (id, name, command) VALUES (?1, ?2, ?3)",
                params![snippet.id, snippet.details.name, snippet.details.command],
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
        let db: &dyn SnippetRepository = &Database::in_memory();
        let draft = |name: &str| SnippetDraft {
            name: name.into(),
            command: "df -h\ndu".into(),
        };
        let saved = db.insert(&draft("a")).unwrap();
        assert!(db.update(&saved.id, &draft("b")).unwrap());
        assert!(!db.update(&"nada".into(), &draft("b")).unwrap());
        let removed = db.remove(&saved.id).unwrap().unwrap();
        assert_eq!(db.remove(&saved.id).unwrap(), None);
        db.restore(&removed).unwrap();
        assert_eq!(db.list().unwrap(), [removed]);
    }
}
