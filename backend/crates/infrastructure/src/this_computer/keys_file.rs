//! O `authorized_keys`, alterado linha a linha.

use std::io;
use std::path::PathBuf;

use russh::keys::{HashAlg, PublicKey};
use sshm_application::ports::{AuthorizedKey, ServerError};
use sshm_domain::authorized_keys::{KeyLine, with_line, without_line};

use crate::files;
use crate::ssh_directory::describe_kind;

pub struct KeysFile {
    path: PathBuf,
    /// Só um administrador lê e altera.
    protected: bool,
}

fn failed(error: impl ToString) -> ServerError {
    ServerError::Keys(error.to_string())
}

impl KeysFile {
    pub fn own(path: PathBuf) -> Self {
        Self {
            path,
            protected: false,
        }
    }

    #[cfg(windows)]
    pub fn protected(path: PathBuf) -> Self {
        Self {
            path,
            protected: true,
        }
    }

    pub fn is_protected(&self) -> bool {
        self.protected
    }

    fn read(&self) -> Result<String, ServerError> {
        match std::fs::read(&self.path) {
            // Um arquivo em outra codificação também não é lido pelo servidor.
            Ok(bytes) => {
                String::from_utf8(bytes).map_err(|_| failed("arquivo em formato desconhecido"))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(failed(e)),
        }
    }

    pub fn list(&self) -> Result<Vec<AuthorizedKey>, ServerError> {
        Ok(self.read()?.lines().filter_map(describe).collect())
    }

    pub fn authorize(&self, line: &str) -> Result<(), ServerError> {
        describe(line).ok_or(ServerError::NotAKey)?;
        match with_line(&self.read()?, line) {
            Some(text) => self.write(&text),
            // Já podia entrar.
            None => Ok(()),
        }
    }

    pub fn revoke(&self, line: &str) -> Result<(), ServerError> {
        match without_line(&self.read()?, line) {
            Some(text) => self.write(&text),
            None => Ok(()),
        }
    }

    /// Guarda o arquivo anterior ao lado antes de trocá-lo.
    fn write(&self, text: &str) -> Result<(), ServerError> {
        let folder = self.path.parent().ok_or_else(|| failed("arquivo"))?;
        if !self.protected {
            files::private_dir(folder).map_err(failed)?;
        }
        if self.path.exists() {
            let mut previous = self.path.clone().into_os_string();
            previous.push(".ssh-manager.bak");
            std::fs::copy(&self.path, previous).map_err(failed)?;
            files::replace(&self.path, text.as_bytes()).map_err(failed)?;
        } else {
            files::create_private(&self.path, text.as_bytes()).map_err(failed)?;
        }
        if self.protected {
            super::system::protect(&self.path).map_err(failed)?;
        }
        Ok(())
    }
}

/// `None` para o que o servidor não reconheceria como chave.
fn describe(line: &str) -> Option<AuthorizedKey> {
    let read = KeyLine::read(line)?;
    let key = PublicKey::from_openssh(&format!("{} {}", read.algorithm, read.material)).ok()?;
    Some(AuthorizedKey {
        kind: describe_kind(&key.algorithm(), &key),
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        comment: read.comment.to_owned(),
        limited: read.options.is_some(),
        line: line.trim().to_owned(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ANA: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ ana";
    const BIA: &str = "from=\"10.0.0.5\" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X bia";

    #[test]
    fn adds_and_removes_without_touching_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".ssh").join("authorized_keys");
        let file = KeysFile::own(path.clone());
        assert_eq!(file.list().unwrap(), []);
        file.authorize(ANA).unwrap();
        std::fs::write(&path, format!("# casa\n{ANA}\nssh-rsa quebrada\n")).unwrap();
        file.authorize(BIA).unwrap();
        file.authorize(BIA).unwrap();
        let keys = file.list().unwrap();
        let seen: Vec<_> = keys
            .iter()
            .map(|k| (k.comment.as_str(), k.limited))
            .collect();
        assert_eq!(seen, [("ana", false), ("bia", true)]);
        assert!(keys[0].fingerprint.starts_with("SHA256:"));
        file.revoke(ANA).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, format!("# casa\nssh-rsa quebrada\n{BIA}\n"));
        let previous = std::fs::read_to_string(path.with_extension("ssh-manager.bak")).unwrap();
        assert!(previous.contains(ANA));
    }

    #[test]
    fn refuses_what_the_server_would_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("authorized_keys");
        let file = KeysFile::own(path.clone());
        assert_eq!(
            file.authorize("ssh-ed25519 AAAA ana"),
            Err(ServerError::NotAKey)
        );
        // O PowerShell grava assim com `>`.
        std::fs::write(&path, [0xFF, 0xFE, 0x73, 0x00]).unwrap();
        assert!(file.list().is_err());
        assert!(file.authorize(ANA).is_err());
        assert_eq!(std::fs::read(&path).unwrap().len(), 4);
    }
}
