//! Chaves e configuração em `~/.ssh`, nos mesmos arquivos que o comando `ssh` usa.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use russh::keys::key::safe_rng;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey, PublicKey, decode_secret_key};
use sshm_application::ports::{KeyStore, KeyStoreError, SshConfigSource, StoreError};
use sshm_domain::key::{KeyInfo, KeyKind, KeyName, PublicKeyInfo};
use sshm_domain::pattern::matches_any;
use sshm_domain::secret::Secret;
use sshm_domain::ssh_config::{split_option, words};
use zeroize::Zeroizing;

use crate::files;

/// Nenhuma chave chega perto disto; evita ler arquivos enormes por engano.
const MAX_KEY_FILE: u64 = 64 * 1024;
const MAX_INCLUDE_DEPTH: usize = 8;

// ------------------------------------------------------------ formatos de chave

pub(crate) enum UnlockError {
    /// Falta a passphrase, ou ela está errada.
    Passphrase,
    Unreadable(String),
}

fn is_private_key(text: &str) -> bool {
    text.starts_with("PuTTY-User-Key-File-")
        || text
            .lines()
            .any(|l| l.starts_with("-----BEGIN ") && l.trim_end().ends_with("PRIVATE KEY-----"))
}

/// Cada formato indica de um jeito que a chave está protegida.
fn is_encrypted(text: &str) -> bool {
    if text.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return PrivateKey::from_openssh(text).is_ok_and(|key| key.is_encrypted());
    }
    if text.starts_with("PuTTY-User-Key-File-") {
        return !text.lines().any(|l| l.trim_end() == "Encryption: none");
    }
    text.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----") || text.contains("4,ENCRYPTED")
}

pub(crate) fn unlock(text: &str, passphrase: Option<&Secret>) -> Result<PrivateKey, UnlockError> {
    let encrypted = is_encrypted(text);
    if encrypted && passphrase.is_none() {
        return Err(UnlockError::Passphrase);
    }
    decode_secret_key(text, passphrase.filter(|_| encrypted).map(Secret::expose)).map_err(|e| {
        if encrypted {
            UnlockError::Passphrase
        } else {
            UnlockError::Unreadable(e.to_string())
        }
    })
}

pub(crate) fn describe_kind(algorithm: &Algorithm, key: &PublicKey) -> String {
    match algorithm {
        Algorithm::Ed25519 => "Ed25519".into(),
        Algorithm::Rsa { .. } => match key.key_data().rsa() {
            Some(rsa) => format!("RSA {}", rsa.key_size()),
            None => "RSA".into(),
        },
        Algorithm::Ecdsa { curve } => {
            format!("ECDSA {}", curve.as_str().trim_start_matches("nistp"))
        }
        other => other.as_str().to_owned(),
    }
}

// ------------------------------------------------------------------------ pasta

pub struct SshDirectory {
    dir: PathBuf,
    home: PathBuf,
}

fn failed(error: io::Error) -> KeyStoreError {
    KeyStoreError::Io(error.to_string())
}

fn read_small(path: &Path) -> io::Result<Zeroizing<String>> {
    let file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Com o espaço já reservado, a chave não deixa pedaços pela memória enquanto é lida.
    let size = metadata.len().min(MAX_KEY_FILE);
    let mut text = Zeroizing::new(String::with_capacity(size.try_into().unwrap_or_default()));
    // O tamanho informado só serve para a reserva: há discos que erram nele, e o arquivo pode crescer.
    file.take(MAX_KEY_FILE).read_to_string(&mut text)?;
    Ok(text)
}

impl SshDirectory {
    pub fn new(dir: PathBuf, home: PathBuf) -> Self {
        Self { dir, home }
    }

    fn public_path(&self, name: &KeyName) -> PathBuf {
        self.dir.join(format!("{}.pub", name.as_str()))
    }

    /// Descreve uma chave, ou `None` se o arquivo não for uma.
    fn inspect(&self, name: &KeyName) -> io::Result<Option<KeyInfo>> {
        let path = self.path(name);
        let text = match read_small(&path) {
            Ok(text) if is_private_key(&text) => text,
            // Arquivo binário, ou de outro tipo.
            Ok(_) => return Ok(None),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput
                ) =>
            {
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        // O formato OpenSSH traz a parte pública às claras, mesmo com a chave protegida.
        let public = PrivateKey::from_openssh(text.as_str())
            .map(|key| key.public_key().clone())
            .ok()
            .or_else(|| unlock(&text, None).ok().map(|key| key.public_key().clone()));
        let beside = std::fs::read_to_string(self.public_path(name))
            .ok()
            .and_then(|line| PublicKey::from_openssh(line.trim()).ok());
        // O comentário só existe no `.pub` quando a chave é protegida. Mas o arquivo ao lado
        // pode ser de outra chave, então só vale se for o par desta.
        let public = match (public, beside) {
            (Some(own), Some(file)) if own.key_data() == file.key_data() => Some(file),
            (Some(own), _) => Some(own),
            (None, file) => file,
        };
        let metadata = std::fs::metadata(&path)?;
        let created = metadata.created().or_else(|_| metadata.modified()).ok();
        Ok(Some(KeyInfo {
            name: name.clone(),
            kind: public.as_ref().map_or_else(
                || "Formato antigo".into(),
                |k| describe_kind(&k.algorithm(), k),
            ),
            encrypted: is_encrypted(&text),
            public: public.and_then(|k| {
                Some(PublicKeyInfo {
                    fingerprint: k.fingerprint(HashAlg::Sha256).to_string(),
                    line: k.to_openssh().ok()?,
                })
            }),
            created: created
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_secs()).ok()),
        }))
    }

    /// Grava o par de arquivos. Se um deles falhar ou já existir, nada fica para trás.
    fn save_pair(
        &self,
        name: &KeyName,
        private: &[u8],
        public: &PublicKey,
    ) -> Result<KeyInfo, KeyStoreError> {
        let conflict = |e: io::Error| match e.kind() {
            io::ErrorKind::AlreadyExists => KeyStoreError::AlreadyExists(name.clone()),
            _ => failed(e),
        };
        let line = public
            .to_openssh()
            .map_err(|e| KeyStoreError::Io(e.to_string()))?;
        files::private_dir(&self.dir).map_err(failed)?;
        files::create_private(&self.path(name), private).map_err(conflict)?;
        let saved = files::create_public(&self.public_path(name), format!("{line}\n").as_bytes());
        if let Err(error) = saved {
            let _ = std::fs::remove_file(self.path(name));
            return Err(conflict(error));
        }
        self.get(name)
    }

    fn expand(&self, path: &str) -> PathBuf {
        let home_relative = path
            .strip_prefix("~/")
            .or_else(|| path.strip_prefix("~\\"))
            .or_else(|| path.strip_prefix("%d/"));
        match home_relative {
            Some(rest) => self.home.join(rest),
            None => PathBuf::from(path),
        }
    }

    fn read_config(&self, path: &Path, depth: usize, output: &mut String) -> io::Result<()> {
        let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
        for line in text.lines() {
            match split_option(line) {
                Some((key, value)) if key == "include" => {
                    if depth < MAX_INCLUDE_DEPTH {
                        for included in words(&value).iter().flat_map(|w| self.included(w)) {
                            // Como no OpenSSH, um arquivo incluído que falta não é erro.
                            let _ = self.read_config(&included, depth + 1, output);
                        }
                    }
                }
                _ => {
                    output.push_str(line);
                    output.push('\n');
                }
            }
        }
        Ok(())
    }

    /// Arquivos de um `Include`, que aceita curingas no nome e parte de `~/.ssh`.
    fn included(&self, pattern: &str) -> Vec<PathBuf> {
        let path = self.dir.join(self.expand(pattern));
        let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
        else {
            return Vec::new();
        };
        if !name.contains(['*', '?']) {
            return vec![path];
        }
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| matches_any([name], n))
            })
            .map(|e| e.path())
            .collect();
        found.sort();
        found
    }
}

impl KeyStore for SshDirectory {
    fn list(&self) -> Result<Vec<KeyInfo>, KeyStoreError> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(failed(e)),
        };
        let mut keys: Vec<KeyInfo> = entries
            .flatten()
            .filter_map(|e| KeyName::existing(e.file_name().to_str()?))
            .filter(|name| !name.as_str().ends_with(".pub"))
            // Um arquivo sem permissão de leitura não esconde os demais.
            .filter_map(|name| self.inspect(&name).ok().flatten())
            .collect();
        keys.sort_by(|a, b| {
            b.created
                .cmp(&a.created)
                .then_with(|| a.name.as_str().cmp(b.name.as_str()))
        });
        Ok(keys)
    }

    fn get(&self, name: &KeyName) -> Result<KeyInfo, KeyStoreError> {
        match self.inspect(name) {
            Ok(Some(info)) => Ok(info),
            Ok(None) => Err(KeyStoreError::NotAKey),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Err(KeyStoreError::NotFound(name.clone()))
            }
            Err(e) => Err(failed(e)),
        }
    }

    fn path(&self, name: &KeyName) -> PathBuf {
        self.dir.join(name.as_str())
    }

    fn generate(
        &self,
        name: &KeyName,
        kind: KeyKind,
        passphrase: Option<&Secret>,
    ) -> Result<KeyInfo, KeyStoreError> {
        // Gerar RSA leva segundos; melhor avisar antes que o nome já existe.
        if self.path(name).exists() || self.public_path(name).exists() {
            return Err(KeyStoreError::AlreadyExists(name.clone()));
        }
        let invalid = |e: russh::keys::ssh_key::Error| KeyStoreError::Io(e.to_string());
        let algorithm = match kind {
            KeyKind::Ed25519 => Algorithm::Ed25519,
            KeyKind::Rsa => Algorithm::Rsa { hash: None },
        };
        let mut key = PrivateKey::random(&mut safe_rng(), algorithm).map_err(invalid)?;
        // O comentário vai para os servidores; o nome da chave basta e não expõe o computador.
        key.set_comment(name.as_str());
        let public = key.public_key().clone();
        if let Some(passphrase) = passphrase {
            key = key
                .encrypt(&mut safe_rng(), passphrase.expose())
                .map_err(invalid)?;
        }
        let text = key.to_openssh(LineEnding::LF).map_err(invalid)?;
        self.save_pair(name, text.as_bytes(), &public)
    }

    fn import(
        &self,
        source: &Path,
        name: &KeyName,
        passphrase: Option<&Secret>,
    ) -> Result<KeyInfo, KeyStoreError> {
        let text = read_small(source).map_err(|e| match e.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput => KeyStoreError::NotAKey,
            _ => failed(e),
        })?;
        if !is_private_key(&text) {
            return Err(KeyStoreError::NotAKey);
        }
        // No formato OpenSSH basta copiar: a proteção continua como está e nada precisa ser aberto.
        if let Ok(key) = PrivateKey::from_openssh(text.as_str()) {
            let mut public = key.public_key().clone();
            if public.comment().is_empty() {
                public.set_comment(name.as_str());
            }
            return self.save_pair(name, text.as_bytes(), &public);
        }
        let mut key = unlock(&text, passphrase).map_err(|e| match e {
            UnlockError::Passphrase => KeyStoreError::PassphraseRequired,
            UnlockError::Unreadable(_) => KeyStoreError::NotAKey,
        })?;
        let invalid = |e: russh::keys::ssh_key::Error| KeyStoreError::Io(e.to_string());
        if key.comment().is_empty() {
            key.set_comment(name.as_str());
        }
        let public = key.public_key().clone();
        // Uma chave que veio protegida continua protegida, com a mesma passphrase.
        if let Some(passphrase) = passphrase.filter(|_| is_encrypted(&text)) {
            key = key
                .encrypt(&mut safe_rng(), passphrase.expose())
                .map_err(invalid)?;
        }
        let converted = key.to_openssh(LineEnding::LF).map_err(invalid)?;
        self.save_pair(name, converted.as_bytes(), &public)
    }

    fn text(&self, name: &KeyName) -> Result<Secret, KeyStoreError> {
        // Confere que é mesmo uma chave.
        self.get(name)?;
        let text = read_small(&self.path(name)).map_err(failed)?;
        Ok(Secret::new(text.as_str()))
    }

    fn restore(
        &self,
        name: &KeyName,
        private: &Secret,
        public: Option<&str>,
    ) -> Result<(), KeyStoreError> {
        if !is_private_key(private.expose()) {
            return Err(KeyStoreError::NotAKey);
        }
        if self.path(name).exists() || self.public_path(name).exists() {
            return Err(KeyStoreError::AlreadyExists(name.clone()));
        }
        if let Some(line) = public {
            let public =
                PublicKey::from_openssh(line.trim()).map_err(|_| KeyStoreError::NotAKey)?;
            return self
                .save_pair(name, private.expose().as_bytes(), &public)
                .map(|_| ());
        }
        files::private_dir(&self.dir).map_err(failed)?;
        files::create_private(&self.path(name), private.expose().as_bytes()).map_err(failed)
    }

    fn rename(&self, old: &KeyName, new: &KeyName) -> Result<(), KeyStoreError> {
        self.get(old)?;
        // `rename` sobrescreve o destino sem avisar.
        if self.path(new).exists() || self.public_path(new).exists() {
            return Err(KeyStoreError::AlreadyExists(new.clone()));
        }
        std::fs::rename(self.path(old), self.path(new)).map_err(failed)?;
        match std::fs::rename(self.public_path(old), self.public_path(new)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                let _ = std::fs::rename(self.path(new), self.path(old));
                Err(failed(e))
            }
            _ => Ok(()),
        }
    }

    fn delete(&self, name: &KeyName) -> Result<(), KeyStoreError> {
        // Confere que é mesmo uma chave: nenhum outro arquivo de ~/.ssh pode ser apagado aqui.
        self.get(name)?;
        std::fs::remove_file(self.path(name)).map_err(failed)?;
        match std::fs::remove_file(self.public_path(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        }
    }

    fn find(&self, identity_file: &str) -> Option<KeyName> {
        let path = self.expand(identity_file);
        if path.parent()? != self.dir {
            return None;
        }
        let name = KeyName::existing(path.file_name()?.to_str()?)?;
        self.inspect(&name).ok().flatten().map(|key| key.name)
    }
}

impl SshConfigSource for SshDirectory {
    fn read(&self) -> Result<String, StoreError> {
        let mut text = String::new();
        match self.read_config(&self.dir.join("config"), 0, &mut text) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(StoreError(e.to_string())),
            _ => Ok(text),
        }
    }

    fn default_user(&self) -> String {
        std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "ssh_directory_tests.rs"]
mod tests;
