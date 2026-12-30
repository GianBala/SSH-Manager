use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use sshm_domain::host::{Host, HostAuth, HostId};
use sshm_domain::key::KeyName;
use sshm_domain::secret::Secret;
use sshm_domain::snippet::{Snippet, SnippetId};
use sshm_domain::tunnel::Tunnel;
use thiserror::Error;

use crate::ports::{
    BackupFile, BackupFileError, HostRepository, KeyStore, KeyStoreError, SnippetRepository,
    StoreError, TunnelRepository,
};

/// O arquivo pode acabar em qualquer lugar, então a senha é tudo o que protege as chaves.
const MIN_PASSWORD: usize = 8;

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("use uma senha com pelo menos {MIN_PASSWORD} caracteres")]
    ShortPassword,
    #[error(transparent)]
    File(#[from] BackupFileError),
    #[error(transparent)]
    Key(#[from] KeyStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone)]
pub struct SavedKey {
    pub name: String,
    /// Conteúdo do arquivo. Se a chave tem passphrase, continua protegida por ela.
    pub private: Secret,
    /// Linha do `.pub`.
    pub public: Option<String>,
}

/// Tudo o que vai no backup. As senhas do cofre ficam de fora.
#[derive(Default, Clone)]
pub struct BackupContent {
    pub hosts: Vec<Host>,
    pub keys: Vec<SavedKey>,
    pub snippets: Vec<Snippet>,
    pub tunnels: Vec<Tunnel>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub hosts: usize,
    pub keys: usize,
    pub snippets: usize,
    pub tunnels: usize,
}

pub struct Backup {
    pub hosts: Arc<dyn HostRepository>,
    pub keys: Arc<dyn KeyStore>,
    pub snippets: Arc<dyn SnippetRepository>,
    pub tunnels: Arc<dyn TunnelRepository>,
    pub file: Arc<dyn BackupFile>,
}

impl Backup {
    pub fn export(&self, path: &Path, password: &Secret) -> Result<Count, BackupError> {
        if password.expose().chars().count() < MIN_PASSWORD {
            return Err(BackupError::ShortPassword);
        }
        let keys = self.keys.list()?.into_iter();
        let content = BackupContent {
            hosts: self.hosts.list()?,
            keys: keys
                .map(|key| {
                    Ok(SavedKey {
                        private: self.keys.text(&key.name)?,
                        public: key.public.map(|p| p.line),
                        name: key.name.as_str().to_owned(),
                    })
                })
                .collect::<Result<_, KeyStoreError>>()?,
            snippets: self.snippets.list()?,
            tunnels: self.tunnels.list()?,
        };
        self.file.write(path, password, &content)?;
        Ok(Count {
            hosts: content.hosts.len(),
            keys: content.keys.len(),
            snippets: content.snippets.len(),
            tunnels: content.tunnels.len(),
        })
    }

    /// Traz de volta o que falta. O que já existe aqui fica como está, então repetir a restauração
    /// não duplica nada. Devolve o que foi acrescentado.
    pub fn restore(&self, path: &Path, password: &Secret) -> Result<Count, BackupError> {
        let content = self.file.read(path, password)?;
        let mut added = Count::default();
        let keys = self.restore_keys(content.keys, &mut added)?;
        let snippets = self.restore_snippets(content.snippets, &mut added)?;
        let hosts = self.restore_hosts(content.hosts, &keys, &snippets, &mut added)?;
        self.restore_tunnels(content.tunnels, &hosts, &mut added)?;
        Ok(added)
    }

    /// Devolve o nome que cada chave do backup tem aqui.
    fn restore_keys(
        &self,
        saved: Vec<SavedKey>,
        added: &mut Count,
    ) -> Result<HashMap<String, KeyName>, BackupError> {
        let mut here: Vec<(KeyName, Secret)> = Vec::new();
        for key in self.keys.list()? {
            here.push((key.name.clone(), self.keys.text(&key.name)?));
        }
        let mut names = HashMap::new();
        for key in saved {
            let same = here
                .iter()
                .find(|(_, text)| text.expose() == key.private.expose());
            if let Some((name, _)) = same {
                names.insert(key.name, name.clone());
                continue;
            }
            let Some(name) = KeyName::adapt(&key.name) else {
                continue;
            };
            // Outra chave com este nome não pode ser perdida nem confundida.
            for number in 1.. {
                let Some(name) = name.numbered(number) else {
                    break;
                };
                match self
                    .keys
                    .restore(&name, &key.private, key.public.as_deref())
                {
                    Err(KeyStoreError::AlreadyExists(_)) => {}
                    Err(error) => return Err(error.into()),
                    Ok(()) => {
                        added.keys += 1;
                        names.insert(key.name, name);
                        break;
                    }
                }
            }
        }
        Ok(names)
    }

    fn restore_snippets(
        &self,
        saved: Vec<Snippet>,
        added: &mut Count,
    ) -> Result<HashMap<SnippetId, SnippetId>, BackupError> {
        let here = self.snippets.list()?;
        let mut ids = HashMap::new();
        for mut snippet in saved {
            let Ok(details) = snippet.details.cleaned() else {
                continue;
            };
            snippet.details = details;
            let same = here
                .iter()
                .find(|s| s.id == snippet.id || s.details == snippet.details);
            if let Some(same) = same {
                ids.insert(snippet.id, same.id.clone());
            } else {
                self.snippets.restore(&snippet)?;
                added.snippets += 1;
            }
        }
        Ok(ids)
    }

    fn restore_hosts(
        &self,
        saved: Vec<Host>,
        keys: &HashMap<String, KeyName>,
        snippets: &HashMap<SnippetId, SnippetId>,
        added: &mut Count,
    ) -> Result<HashMap<HostId, HostId>, BackupError> {
        let here = self.hosts.list()?;
        let mut ids = HashMap::new();
        for mut host in saved {
            host.details = host.details.cleaned();
            if let HostAuth::Key(name) = &host.details.auth
                && let Some(name) = keys.get(name.as_str())
            {
                host.details.auth = HostAuth::Key(name.clone());
            }
            if let Some(id) = host
                .details
                .snippet
                .as_ref()
                .and_then(|id| snippets.get(id))
            {
                host.details.snippet = Some(id.clone());
            }
            let same = here
                .iter()
                .find(|h| h.id == host.id || h.details == host.details);
            if let Some(same) = same {
                ids.insert(host.id, same.id.clone());
            } else {
                self.hosts.restore(&host)?;
                added.hosts += 1;
            }
        }
        Ok(ids)
    }

    fn restore_tunnels(
        &self,
        saved: Vec<Tunnel>,
        hosts: &HashMap<HostId, HostId>,
        added: &mut Count,
    ) -> Result<(), BackupError> {
        let here = self.tunnels.list()?;
        for mut tunnel in saved {
            if let Some(id) = hosts.get(&tunnel.details.host) {
                tunnel.details.host = id.clone();
            }
            let Ok(details) = tunnel.details.cleaned() else {
                continue;
            };
            tunnel.details = details;
            let exists = here
                .iter()
                .any(|t| t.id == tunnel.id || t.details == tunnel.details);
            if !exists {
                self.tunnels.restore(&tunnel)?;
                added.tunnels += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
