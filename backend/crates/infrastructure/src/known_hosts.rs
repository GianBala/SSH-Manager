use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use russh::keys::known_hosts::{known_host_keys_path, learn_known_hosts_path};
use russh::keys::{HashAlg, PublicKey};
use sshm_application::ports::{ServerKeyStore, StoreError};
use sshm_domain::server_identity::ServerKey;
use sshm_domain::target::Endpoint;

/// Usa o mesmo arquivo `known_hosts` do comando `ssh`.
pub struct KnownHostsFile {
    path: PathBuf,
    writing: Mutex<()>,
}

impl KnownHostsFile {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Mutex::new(()),
        }
    }
}

pub(crate) fn describe(key: &PublicKey) -> Result<ServerKey, russh::keys::ssh_key::Error> {
    Ok(ServerKey {
        algorithm: key.algorithm().as_str().to_owned(),
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        encoded: key.to_openssh()?,
    })
}

fn failed(error: impl std::fmt::Display) -> StoreError {
    StoreError(error.to_string())
}

impl ServerKeyStore for KnownHostsFile {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError> {
        // A biblioteca trata arquivo ilegível como vazio, o que transformaria um servidor
        // conhecido em "primeira conexão". Só a ausência do arquivo é aceita.
        match std::fs::File::open(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(failed(e)),
            Ok(_) => {}
        }
        known_host_keys_path(endpoint.address(), endpoint.port(), &self.path)
            .map_err(failed)?
            .iter()
            .map(|(_, key)| describe(key).map_err(failed))
            .collect()
    }

    fn trust(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError> {
        let _guard = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let key = PublicKey::from_openssh(&key.encoded).map_err(failed)?;
        learn_known_hosts_path(endpoint.address(), endpoint.port(), &key, &self.path)
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";

    #[test]
    fn remembers_a_trusted_server_per_port() {
        let dir = tempfile::tempdir().unwrap();
        let store = KnownHostsFile::new(dir.path().join(".ssh/known_hosts"));
        let endpoint = Endpoint::new("exemplo.com", 2222).unwrap();
        assert!(store.recorded(&endpoint).unwrap().is_empty());

        let key = describe(&PublicKey::from_openssh(KEY).unwrap()).unwrap();
        store.trust(&endpoint, &key).unwrap();
        assert_eq!(store.recorded(&endpoint).unwrap(), [key]);
        assert!(
            store
                .recorded(&Endpoint::new("exemplo.com", 22).unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn unreadable_file_is_an_error_not_a_first_connection() {
        let dir = tempfile::tempdir().unwrap();
        // Um diretório no lugar do arquivo não pode ser lido como known_hosts.
        let store = KnownHostsFile::new(dir.path().to_path_buf());
        assert!(
            store
                .recorded(&Endpoint::new("exemplo.com", 22).unwrap())
                .is_err()
        );
    }
}
