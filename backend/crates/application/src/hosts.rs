use std::sync::{Arc, Mutex};

use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::secret::Secret;
use sshm_domain::ssh_config;
use thiserror::Error;

use crate::ports::{HostRepository, KeyStore, SecretId, SshConfigSource, StoreError};
use crate::secrets::{Secrets, SecretsError};
use crate::{blocking, lock};

/// Acima disso, a lista já não ajuda a achar nada.
const MAX_FAVORITES: usize = 50;

#[derive(Debug, Error)]
pub enum HostsError {
    #[error("este host não existe mais")]
    NotFound,
    #[error("este host já tem {MAX_FAVORITES} pastas favoritas")]
    TooManyFavorites,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Secrets(#[from] SecretsError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCandidate {
    /// Nome no arquivo, que identifica o candidato.
    pub alias: String,
    pub details: HostDraft,
    /// Já existe um host com o mesmo endereço, porta e usuário.
    pub already_saved: bool,
    /// O arquivo aponta para uma chave que não está em `~/.ssh`.
    pub key_not_found: bool,
    /// Depende de um servidor intermediário, que o aplicativo não oferece.
    pub needs_proxy: bool,
}

struct Removed {
    host: Host,
    password: Option<Secret>,
    /// O destino da senha.
    login: Option<String>,
}

pub struct Hosts {
    repository: Arc<dyn HostRepository>,
    keys: Arc<dyn KeyStore>,
    config: Arc<dyn SshConfigSource>,
    secrets: Secrets,
    /// Último host removido e a senha dele, para o Desfazer. Nunca sai do processo.
    removed: Mutex<Option<Removed>>,
    favorites: Mutex<()>,
}

impl Hosts {
    pub fn new(
        repository: Arc<dyn HostRepository>,
        keys: Arc<dyn KeyStore>,
        config: Arc<dyn SshConfigSource>,
        secrets: Secrets,
    ) -> Self {
        Self {
            repository,
            keys,
            config,
            secrets,
            removed: Mutex::default(),
            favorites: Mutex::default(),
        }
    }

    pub fn list(&self) -> Result<Vec<Host>, HostsError> {
        Ok(self.repository.list()?)
    }

    pub fn create(&self, details: HostDraft) -> Result<Host, HostsError> {
        Ok(self.repository.insert(&details.cleaned())?)
    }

    pub fn update(&self, id: &HostId, details: HostDraft) -> Result<(), HostsError> {
        let details = details.cleaned();
        let before = self
            .repository
            .get(id)?
            .ok_or(HostsError::NotFound)?
            .details;
        // Antes da mudança: se algo falhar no meio, a senha nunca fica valendo para outro destino.
        if before.login() != details.login() && self.repository.password_login(id)?.is_none() {
            self.repository.set_password_login(id, &before.login())?;
        }
        if self.repository.update(id, &details)? {
            Ok(())
        } else {
            Err(HostsError::NotFound)
        }
    }

    /// Marca ou desmarca uma pasta do servidor como favorita.
    pub fn set_favorite(
        &self,
        id: &HostId,
        folder: &str,
        favorite: bool,
    ) -> Result<(), HostsError> {
        // Dois cliques seguidos não podem ler a mesma lista e perder uma das mudanças.
        let _turn = lock(&self.favorites);
        let host = self.repository.get(id)?.ok_or(HostsError::NotFound)?;
        let mut folders = host.favorites;
        folders.retain(|f| f != folder);
        if favorite {
            if folders.len() >= MAX_FAVORITES {
                return Err(HostsError::TooManyFavorites);
            }
            folders.push(folder.to_owned());
        }
        if self.repository.set_favorites(id, &folders)? {
            Ok(())
        } else {
            Err(HostsError::NotFound)
        }
    }

    /// Uma falha do cofre não impede a exclusão. Devolve `false` se a senha pode ter ficado nele.
    pub async fn remove(&self, id: &HostId) -> Result<bool, HostsError> {
        let secret_id = SecretId::HostPassword(id.clone());
        let password = self.secrets.get(secret_id.clone()).await;
        let login = self.repository.password_login(id)?;
        let host = self.repository.remove(id)?.ok_or(HostsError::NotFound)?;
        let clean = password.is_ok();
        let password = password.ok().flatten();
        let saved = password.is_some();
        *lock(&self.removed) = Some(Removed {
            host,
            password,
            login,
        });
        Ok(clean && (!saved || self.secrets.delete(secret_id).await.is_ok()))
    }

    /// Desfaz a remoção mais recente, com a senha guardada.
    pub async fn restore(&self, id: &HostId) -> Result<(), HostsError> {
        let Removed {
            host,
            password,
            login,
        } = lock(&self.removed)
            .take_if(|removed| removed.host.id == *id)
            .ok_or(HostsError::NotFound)?;
        self.repository.restore(&host)?;
        if let Some(login) = login {
            self.repository.set_password_login(id, &login)?;
        }
        if let Some(password) = password {
            self.secrets
                .set(SecretId::HostPassword(host.id), password)
                .await?;
        }
        Ok(())
    }

    /// `None` se o cofre estiver bloqueado; saber disso não justifica pedir a senha mestra.
    pub async fn has_password(&self, id: &HostId) -> Result<Option<bool>, HostsError> {
        Ok(self
            .secrets
            .exists(SecretId::HostPassword(id.clone()))
            .await?)
    }

    /// O destino da senha guardada, se não for o atual. Ela não é usada até o usuário permitir.
    pub fn password_elsewhere(&self, id: &HostId) -> Result<Option<String>, HostsError> {
        let host = self.repository.get(id)?.ok_or(HostsError::NotFound)?;
        let login = self.repository.password_login(id)?;
        Ok(login.filter(|login| *login != host.details.login()))
    }

    /// O usuário confirmou que a senha guardada também vale no destino atual.
    pub fn keep_password(&self, id: &HostId) -> Result<(), HostsError> {
        let host = self.repository.get(id)?.ok_or(HostsError::NotFound)?;
        Ok(self
            .repository
            .set_password_login(id, &host.details.login())?)
    }

    /// Guarda a senha do host no cofre, ou a apaga com `None`.
    pub async fn set_password(
        &self,
        id: &HostId,
        password: Option<Secret>,
    ) -> Result<(), HostsError> {
        let host = self.repository.get(id)?.ok_or(HostsError::NotFound)?;
        let secret_id = SecretId::HostPassword(id.clone());
        match password {
            Some(password) => {
                self.secrets.set(secret_id, password).await?;
                self.repository
                    .set_password_login(id, &host.details.login())?;
            }
            None => self.secrets.delete(secret_id).await?,
        }
        Ok(())
    }

    /// Mostra o que há em `~/.ssh/config`, sem gravar nada.
    pub async fn preview_import(&self, group: &str) -> Result<Vec<ImportCandidate>, HostsError> {
        let saved = self.repository.list()?;
        let group = group.to_owned();
        let (config, keys) = (Arc::clone(&self.config), Arc::clone(&self.keys));
        blocking(move || {
            let default_user = config.default_user();
            let found = ssh_config::parse(&config.read()?);
            Ok(found
                .into_iter()
                .map(|entry| {
                    let key = entry.identity_files.iter().find_map(|f| keys.find(f));
                    let details = HostDraft {
                        name: entry.alias.clone(),
                        group: group.clone(),
                        address: entry.address,
                        port: entry.port,
                        user: entry.user.unwrap_or_else(|| default_user.clone()),
                        auth: key.clone().map_or(HostAuth::Password, HostAuth::Key),
                        snippet: None,
                        folder: String::new(),
                    }
                    .cleaned();
                    ImportCandidate {
                        alias: entry.alias,
                        already_saved: saved.iter().any(|h| same_login(&h.details, &details)),
                        key_not_found: key.is_none() && !entry.identity_files.is_empty(),
                        needs_proxy: entry.needs_proxy,
                        details,
                    }
                })
                .collect())
        })
        .await
    }

    /// Grava os candidatos escolhidos na prévia. Devolve quantos foram criados.
    pub async fn import(&self, aliases: &[String], group: &str) -> Result<usize, HostsError> {
        let chosen: Vec<_> = self
            .preview_import(group)
            .await?
            .into_iter()
            .filter(|c| aliases.contains(&c.alias) && !c.already_saved)
            .collect();
        for candidate in &chosen {
            self.repository.insert(&candidate.details)?;
        }
        Ok(chosen.len())
    }
}

fn same_login(a: &HostDraft, b: &HostDraft) -> bool {
    a.address.eq_ignore_ascii_case(&b.address) && a.port == b.port && a.user == b.user
}

#[cfg(test)]
#[path = "hosts_tests.rs"]
mod tests;
