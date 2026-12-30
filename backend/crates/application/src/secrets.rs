use std::sync::Arc;

use sshm_domain::secret::Secret;
use thiserror::Error;

use crate::blocking;
use crate::ports::{Question, SecretId, SecretVault, UserInterface, VaultError};

#[derive(Debug, Error)]
pub enum SecretsError {
    #[error("o segredo não foi guardado porque o cofre continua bloqueado")]
    StillLocked,
    #[error(transparent)]
    Vault(#[from] VaultError),
}

/// Cofre que se desbloqueia perguntando a senha mestra quando preciso.
#[derive(Clone)]
pub struct Secrets {
    vault: Arc<dyn SecretVault>,
    ui: Arc<dyn UserInterface>,
}

impl Secrets {
    pub fn new(vault: Arc<dyn SecretVault>, ui: Arc<dyn UserInterface>) -> Self {
        Self { vault, ui }
    }

    /// `None` também quando o usuário prefere não desbloquear o cofre.
    pub async fn get(&self, id: SecretId) -> Result<Option<Secret>, SecretsError> {
        loop {
            let (vault, key) = (Arc::clone(&self.vault), id.clone());
            match blocking(move || vault.get(&key)).await {
                // Um cofre que ainda não foi criado está vazio.
                Err(VaultError::Locked { create: true }) => return Ok(None),
                Err(VaultError::Locked { create: false }) => {
                    if !self.unlock(false).await? {
                        return Ok(None);
                    }
                }
                other => return Ok(other?),
            }
        }
    }

    /// Diz se há um segredo, sem perguntar nada. `None` se o cofre estiver bloqueado.
    pub async fn exists(&self, id: SecretId) -> Result<Option<bool>, SecretsError> {
        let vault = Arc::clone(&self.vault);
        match blocking(move || vault.get(&id)).await {
            Err(VaultError::Locked { create: true }) => Ok(Some(false)),
            Err(VaultError::Locked { create: false }) => Ok(None),
            other => Ok(Some(other?.is_some())),
        }
    }

    pub async fn set(&self, id: SecretId, secret: Secret) -> Result<(), SecretsError> {
        loop {
            let (vault, key, value) = (Arc::clone(&self.vault), id.clone(), secret.clone());
            match blocking(move || vault.set(&key, &value)).await {
                Err(VaultError::Locked { create }) => {
                    if !self.unlock(create).await? {
                        return Err(SecretsError::StillLocked);
                    }
                }
                other => return Ok(other?),
            }
        }
    }

    pub async fn delete(&self, id: SecretId) -> Result<(), SecretsError> {
        loop {
            let (vault, key) = (Arc::clone(&self.vault), id.clone());
            match blocking(move || vault.delete(&key)).await {
                Err(VaultError::Locked { create: true }) => return Ok(()),
                Err(VaultError::Locked { create: false }) => {
                    if !self.unlock(false).await? {
                        return Err(SecretsError::StillLocked);
                    }
                }
                other => return Ok(other?),
            }
        }
    }

    /// Devolve `false` se o usuário cancelar.
    async fn unlock(&self, create: bool) -> Result<bool, SecretsError> {
        let mut retry = false;
        loop {
            let question = Question::MasterPassword { create, retry };
            let Some(password) = self
                .ui
                .ask(question)
                .await
                .and_then(|a| a.values.into_iter().next())
            else {
                return Ok(false);
            };
            let vault = Arc::clone(&self.vault);
            match blocking(move || vault.unlock(&password)).await {
                Ok(()) => return Ok(true),
                Err(VaultError::WrongMasterPassword) => retry = true,
                Err(error) => return Err(error.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeUser, MemoryVault};

    fn id() -> SecretId {
        SecretId::HostPassword("h".into())
    }

    #[tokio::test]
    async fn locked_vault_asks_again_after_a_wrong_master_password() {
        let vault = Arc::new(MemoryVault::locked("mestra"));
        let ui = Arc::new(FakeUser::default());
        ui.will_answer(&["errada"], false);
        ui.will_answer(&["mestra"], false);
        let secrets = Secrets::new(vault, Arc::clone(&ui) as _);
        secrets.set(id(), Secret::new("x")).await.unwrap();
        let retries: Vec<_> = ui.asked();
        assert_eq!(
            retries,
            [
                Question::MasterPassword {
                    create: false,
                    retry: false
                },
                Question::MasterPassword {
                    create: false,
                    retry: true
                },
            ]
        );
        assert_eq!(secrets.get(id()).await.unwrap().unwrap().expose(), "x");
    }

    #[tokio::test]
    async fn giving_up_on_the_vault_is_not_an_error_when_reading() {
        let ui = Arc::new(FakeUser::default());
        let secrets = Secrets::new(Arc::new(MemoryVault::locked("m")), ui);
        assert!(secrets.get(id()).await.unwrap().is_none());
        let refused = secrets.set(id(), Secret::new("x")).await;
        assert!(matches!(refused, Err(SecretsError::StillLocked)));
    }
}
