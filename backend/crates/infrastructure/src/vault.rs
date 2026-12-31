//! Onde ficam senhas e passphrases: no cofre do sistema ou, sem ele, em um arquivo cifrado.

use std::collections::BTreeMap;
use std::io::ErrorKind;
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

fn parse(content: &[u8]) -> Result<Entries, VaultError> {
    let entries: BTreeMap<String, String> = serde_json::from_slice(content).map_err(failed)?;
    Ok(entries
        .into_iter()
        .map(|(k, v)| (k, Zeroizing::new(v)))
        .collect())
}

/// Arquivo cifrado por uma senha mestra, informada uma vez por execução do aplicativo.
///
/// Outra janela do aplicativo pode usar o mesmo arquivo: ele é relido a cada uso, com uma trava ao
/// lado, para uma nunca apagar o que a outra guardou.
pub struct FileVault {
    path: PathBuf,
    key: Mutex<Option<BoxKey>>,
}

impl FileVault {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            key: Mutex::default(),
        }
    }

    fn read(&self) -> Result<Option<Vec<u8>>, VaultError> {
        match std::fs::read(&self.path) {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    /// Entrega o que está guardado agora. A trava dura até o fim de `work`.
    fn with<T>(
        &self,
        work: impl FnOnce(&BoxKey, Entries) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let mut state = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        let locked = |create| Err(VaultError::Locked { create });
        let Some(key) = state.as_ref() else {
            return locked(!self.path.exists());
        };
        let _lock = files::lock(&self.path.with_extension("trava")).map_err(failed)?;
        let entries = match self.read()? {
            None => Entries::new(),
            Some(file) => match key.reopen(LABEL, &file).map_err(failed)? {
                Some(content) => parse(&content)?,
                // Outra janela criou o cofre com outra senha mestra.
                None => {
                    *state = None;
                    return locked(false);
                }
            },
        };
        work(key, entries)
    }

    fn save(&self, key: &BoxKey, entries: &Entries) -> Result<(), VaultError> {
        let plain: BTreeMap<&str, &str> = entries
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let json = Zeroizing::new(serde_json::to_vec(&plain).map_err(failed)?);
        let sealed = key.seal(LABEL, &json).map_err(failed)?;
        files::replace(&self.path, &sealed).map_err(failed)
    }
}

impl SecretVault for FileVault {
    fn get(&self, id: &SecretId) -> Result<Option<Secret>, VaultError> {
        self.with(|_, entries| Ok(entries.get(&account(id)).map(|s| Secret::new(s.as_str()))))
    }

    fn set(&self, id: &SecretId, secret: &Secret) -> Result<(), VaultError> {
        self.with(|key, mut entries| {
            entries.insert(account(id), Zeroizing::new(secret.expose().to_owned()));
            self.save(key, &entries)
        })
    }

    fn delete(&self, id: &SecretId) -> Result<(), VaultError> {
        self.with(|key, mut entries| match entries.remove(&account(id)) {
            Some(_) => self.save(key, &entries),
            None => Ok(()),
        })
    }

    fn unlock(&self, master_password: &Secret) -> Result<(), VaultError> {
        let mut state = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        let key = match self.read()? {
            Some(file) => {
                let (key, content) = BoxKey::open(master_password, LABEL, &file)
                    .map_err(failed)?
                    .ok_or(VaultError::WrongMasterPassword)?;
                parse(&content)?;
                key
            }
            None => BoxKey::create(master_password).map_err(failed)?,
        };
        *state = Some(key);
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

    fn host(id: impl ToString) -> SecretId {
        SecretId::HostPassword(id.to_string())
    }

    #[test]
    fn two_windows_never_erase_each_others_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cofre");
        let master = Secret::new("mestra");
        let open = || {
            let vault = FileVault::new(path.clone());
            vault.unlock(&master).unwrap();
            vault
        };
        let first = open();
        first.set(&host("antes"), &Secret::new("x")).unwrap();
        let second = open();
        std::thread::scope(|scope| {
            for (name, vault) in [("a", &first), ("b", &second)] {
                scope.spawn(move || {
                    for i in 0..20 {
                        let id = host(format!("{name}{i}"));
                        vault.set(&id, &Secret::new("x")).unwrap();
                    }
                });
            }
        });
        second.delete(&host("antes")).unwrap();
        // O que uma guarda ou apaga já vale na outra.
        for vault in [&first, &second, &open()] {
            assert!(vault.get(&host("antes")).unwrap().is_none());
            for name in ["a", "b"] {
                for i in 0..20 {
                    let found = vault.get(&host(format!("{name}{i}"))).unwrap();
                    assert!(found.is_some(), "{name}{i}");
                }
            }
        }
    }

    #[test]
    fn two_windows_creating_the_vault_end_up_with_one_master_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cofre");
        let (first, second) = (FileVault::new(path.clone()), FileVault::new(path));
        first.unlock(&Secret::new("primeira")).unwrap();
        second.unlock(&Secret::new("segunda")).unwrap();
        first.set(&host(1), &Secret::new("x")).unwrap();
        let refused = second.set(&host(2), &Secret::new("y"));
        assert!(matches!(refused, Err(VaultError::Locked { create: false })));
        second.unlock(&Secret::new("primeira")).unwrap();
        second.set(&host(2), &Secret::new("y")).unwrap();
        assert!(first.get(&host(1)).unwrap().is_some());
        assert!(first.get(&host(2)).unwrap().is_some());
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
