//! Onde ficam senhas e passphrases: no cofre do sistema ou, sem ele, em um arquivo cifrado.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use keyring::{Entry, Error as KeyringError};
use sshm_application::ports::{SecretId, SecretVault, VaultError};
use sshm_domain::secret::Secret;
use zeroize::Zeroizing;

use crate::files;
use crate::sealed_box::BoxKey;

fn failed(error: impl std::fmt::Display) -> VaultError {
    VaultError::Failed(error.to_string())
}

fn account(id: &SecretId) -> String {
    match id {
        SecretId::HostPassword(host) => format!("host:{host}"),
        SecretId::KeyPassphrase(key) => format!("key:{key}"),
    }
}

/// Cofre do Windows ou do ambiente gráfico do Linux. Se o sistema não oferece um, usa o arquivo.
pub struct Vault {
    service: String,
    file: FileVault,
}

impl Vault {
    /// `service` separa as entradas deste aplicativo das demais no cofre do sistema.
    pub fn new(service: impl Into<String>, fallback: PathBuf) -> Self {
        Self {
            service: service.into(),
            file: FileVault::new(fallback),
        }
    }

    /// Executa no cofre do sistema. `None` quando ele não está disponível.
    fn in_system<T>(
        &self,
        id: &SecretId,
        work: impl FnOnce(&Entry) -> keyring::Result<T>,
    ) -> Option<Result<Option<T>, VaultError>> {
        match Entry::new(&self.service, &account(id)).and_then(|entry| work(&entry)) {
            Ok(value) => Some(Ok(Some(value))),
            Err(KeyringError::NoEntry) => Some(Ok(None)),
            Err(KeyringError::NoDefaultStore | KeyringError::NoStorageAccess(_)) => None,
            // No Linux, a falta do serviço de segredos aparece como falha da plataforma.
            Err(KeyringError::PlatformFailure(_)) if cfg!(unix) => None,
            Err(error) => Some(Err(failed(error))),
        }
    }
}

impl SecretVault for Vault {
    fn get(&self, id: &SecretId) -> Result<Option<Secret>, VaultError> {
        match self.in_system(id, Entry::get_password) {
            Some(found) => Ok(found?.map(Secret::new)),
            None => self.file.get(id),
        }
    }

    fn set(&self, id: &SecretId, secret: &Secret) -> Result<(), VaultError> {
        match self.in_system(id, |entry| entry.set_password(secret.expose())) {
            Some(saved) => saved.map(|_| ()),
            None => self.file.set(id, secret),
        }
    }

    fn delete(&self, id: &SecretId) -> Result<(), VaultError> {
        match self.in_system(id, Entry::delete_credential) {
            Some(deleted) => deleted.map(|_| ()),
            None => self.file.delete(id),
        }
    }

    fn unlock(&self, master_password: &Secret) -> Result<(), VaultError> {
        self.file.unlock(master_password)
    }
}

const LABEL: &[u8] = b"SSHM-COFRE-1\n";

type Entries = BTreeMap<String, Zeroizing<String>>;

struct Unlocked {
    key: BoxKey,
    entries: Entries,
}

/// Arquivo cifrado por uma senha mestra, aberto uma vez por execução do aplicativo.
pub struct FileVault {
    path: PathBuf,
    state: Mutex<Option<Unlocked>>,
}

impl FileVault {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            state: Mutex::default(),
        }
    }

    fn with<T>(
        &self,
        work: impl FnOnce(&mut Unlocked) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match state.as_mut() {
            Some(unlocked) => work(unlocked),
            None => Err(VaultError::Locked {
                create: !self.path.exists(),
            }),
        }
    }

    /// Grava antes de valer na memória, para as duas nunca divergirem.
    fn commit(&self, unlocked: &mut Unlocked, entries: Entries) -> Result<(), VaultError> {
        let plain: BTreeMap<&str, &str> = entries
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let json = Zeroizing::new(serde_json::to_vec(&plain).map_err(failed)?);
        let sealed = unlocked.key.seal(LABEL, &json).map_err(failed)?;
        files::replace(&self.path, &sealed).map_err(failed)?;
        unlocked.entries = entries;
        Ok(())
    }
}

impl SecretVault for FileVault {
    fn get(&self, id: &SecretId) -> Result<Option<Secret>, VaultError> {
        self.with(|u| Ok(u.entries.get(&account(id)).map(|s| Secret::new(s.as_str()))))
    }

    fn set(&self, id: &SecretId, secret: &Secret) -> Result<(), VaultError> {
        self.with(|u| {
            let mut entries = u.entries.clone();
            entries.insert(account(id), Zeroizing::new(secret.expose().to_owned()));
            self.commit(u, entries)
        })
    }

    fn delete(&self, id: &SecretId) -> Result<(), VaultError> {
        self.with(|u| {
            let mut entries = u.entries.clone();
            match entries.remove(&account(id)) {
                Some(_) => self.commit(u, entries),
                None => Ok(()),
            }
        })
    }

    fn unlock(&self, master_password: &Secret) -> Result<(), VaultError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let unlocked = match std::fs::read(&self.path) {
            Ok(file) => {
                let (key, content) = BoxKey::open(master_password, LABEL, &file)
                    .map_err(failed)?
                    .ok_or(VaultError::WrongMasterPassword)?;
                let entries: BTreeMap<String, String> =
                    serde_json::from_slice(&content).map_err(failed)?;
                Unlocked {
                    key,
                    entries: entries
                        .into_iter()
                        .map(|(k, v)| (k, Zeroizing::new(v)))
                        .collect(),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Unlocked {
                key: BoxKey::create(master_password).map_err(failed)?,
                entries: Entries::new(),
            },
            Err(e) => return Err(failed(e)),
        };
        *state = Some(unlocked);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_vault_keeps_secrets_across_runs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cofre");
        let (a, b) = (
            SecretId::HostPassword("1".into()),
            SecretId::KeyPassphrase("1".into()),
        );
        let vault = FileVault::new(path.clone());
        assert!(matches!(
            vault.get(&a),
            Err(VaultError::Locked { create: true })
        ));
        vault.unlock(&Secret::new("mestra")).unwrap();
        vault.set(&a, &Secret::new("s3nh@-única")).unwrap();
        vault.set(&b, &Secret::new("frase")).unwrap();
        vault.delete(&b).unwrap();

        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(4).any(|w| w == b"s3nh" || w == b"host"));

        let vault = FileVault::new(path);
        assert!(matches!(
            vault.get(&a),
            Err(VaultError::Locked { create: false })
        ));
        let wrong = vault.unlock(&Secret::new("outra"));
        assert!(matches!(wrong, Err(VaultError::WrongMasterPassword)));
        vault.unlock(&Secret::new("mestra")).unwrap();
        assert_eq!(vault.get(&a).unwrap().unwrap().expose(), "s3nh@-única");
        assert!(vault.get(&b).unwrap().is_none());
    }

    /// Usa o cofre real da máquina, com um nome de serviço próprio, e apaga o que criou.
    #[test]
    #[ignore = "usa o cofre do sistema"]
    fn system_vault_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let fallback = dir.path().join("cofre");
        let vault = Vault::new("SSH Manager (teste automático)", fallback.clone());
        let id = SecretId::HostPassword("teste".into());
        vault.set(&id, &Secret::new("çenha ✓")).unwrap();
        assert_eq!(vault.get(&id).unwrap().unwrap().expose(), "çenha ✓");
        vault.delete(&id).unwrap();
        assert!(vault.get(&id).unwrap().is_none());
        vault.delete(&id).unwrap();
        assert!(!fallback.exists(), "deveria ter usado o cofre do sistema");
    }
}
