use std::sync::{Arc, Mutex};

use sshm_domain::snippet::{EmptySnippet, Snippet, SnippetDraft, SnippetId};
use thiserror::Error;

use crate::lock;
use crate::ports::{SnippetRepository, StoreError};

#[derive(Debug, Error)]
pub enum SnippetsError {
    #[error("este snippet não existe mais")]
    NotFound,
    #[error(transparent)]
    Empty(#[from] EmptySnippet),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Comandos salvos pelo usuário.
pub struct Snippets {
    repository: Arc<dyn SnippetRepository>,
    /// O último removido, para o Desfazer. Os hosts que o usam continuam apontando para ele.
    removed: Mutex<Option<Snippet>>,
}

impl Snippets {
    pub fn new(repository: Arc<dyn SnippetRepository>) -> Self {
        Self {
            repository,
            removed: Mutex::default(),
        }
    }

    pub fn list(&self) -> Result<Vec<Snippet>, SnippetsError> {
        Ok(self.repository.list()?)
    }

    pub fn create(&self, details: &SnippetDraft) -> Result<Snippet, SnippetsError> {
        Ok(self.repository.insert(&details.cleaned()?)?)
    }

    pub fn update(&self, id: &SnippetId, details: &SnippetDraft) -> Result<(), SnippetsError> {
        let found = self.repository.update(id, &details.cleaned()?)?;
        found.then_some(()).ok_or(SnippetsError::NotFound)
    }

    pub fn remove(&self, id: &SnippetId) -> Result<(), SnippetsError> {
        let snippet = self.repository.remove(id)?;
        *lock(&self.removed) = Some(snippet.ok_or(SnippetsError::NotFound)?);
        Ok(())
    }

    /// Desfaz a remoção mais recente.
    pub fn restore(&self, id: &SnippetId) -> Result<(), SnippetsError> {
        let snippet = lock(&self.removed)
            .take_if(|s| s.id == *id)
            .ok_or(SnippetsError::NotFound)?;
        Ok(self.repository.restore(&snippet)?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::fakes::MemorySnippets;

    #[test]
    fn saves_cleaned_and_undoes_the_removal() {
        let snippets = Snippets::new(Arc::new(MemorySnippets::default()));
        let draft = |name: &str| SnippetDraft {
            name: name.into(),
            command: "df -h\n".into(),
        };
        assert!(snippets.create(&draft(" ")).is_err());
        let saved = snippets.create(&draft("Disco")).unwrap();
        assert_eq!(saved.details.command, "df -h");
        snippets.update(&saved.id, &draft("Espaço")).unwrap();
        snippets.remove(&saved.id).unwrap();
        assert!(matches!(
            snippets.update(&saved.id, &draft("x")),
            Err(SnippetsError::NotFound)
        ));
        snippets.restore(&saved.id).unwrap();
        assert_eq!(snippets.list().unwrap()[0].details.name, "Espaço");
        assert!(snippets.restore(&saved.id).is_err());
    }
}
