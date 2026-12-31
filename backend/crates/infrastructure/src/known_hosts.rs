use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use data_encoding::BASE64;
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{HashAlg, PublicKey};
use sha1::Sha1;
use sshm_application::ports::{ServerKeyStore, StoreError};
use sshm_domain::pattern::matches_any;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::target::Endpoint;

use crate::files;

/// Usa o mesmo arquivo `known_hosts` do comando `ssh`.
///
/// O leitor da biblioteca russh não serve aqui: trata arquivo ilegível como vazio e conta as
/// linhas errado quando há comentários, o que apagaria a entrada errada ao trocar uma chave.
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

    /// Só a ausência do arquivo conta como vazio. Qualquer outro erro impede a conexão, para um
    /// servidor conhecido não passar por "primeira conexão".
    fn read(&self) -> Result<String, StoreError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(failed(e)),
        }
    }

    fn write(&self, content: &str) -> Result<(), StoreError> {
        if let Some(dir) = self.path.parent() {
            files::private_dir(dir).map_err(failed)?;
        }
        files::replace(&self.path, content.as_bytes()).map_err(failed)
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

/// Nome do servidor como aparece no arquivo.
fn token(endpoint: &Endpoint) -> String {
    match endpoint.port() {
        22 => endpoint.address().to_owned(),
        port => format!("[{}]:{port}", endpoint.address()),
    }
}

/// Uma linha com chave. Comentários e marcadores (`@cert-authority`, `@revoked`) ficam de fora.
struct Entry<'a> {
    names: &'a str,
    /// Tipo e chave, sem o comentário.
    key: String,
}

fn entry(line: &str) -> Option<Entry<'_>> {
    let mut fields = line.split_whitespace();
    let names = fields.next().filter(|n| !n.starts_with(['#', '@']))?;
    let key = format!("{} {}", fields.next()?, fields.next()?);
    Some(Entry { names, key })
}

/// A chave proibida de uma linha `@revoked`.
fn revoked_entry(line: &str) -> Option<Entry<'_>> {
    entry(line.trim_start().strip_prefix("@revoked")?)
}

/// Nomes podem ser gravados como `|1|sal|HMAC-SHA1(sal, nome)`.
fn hash_matches(name: &str, token: &str) -> bool {
    let decode = |text: &str| BASE64.decode(text.as_bytes()).ok();
    let hashed = name
        .strip_prefix("|1|")
        .and_then(|rest| rest.split_once('|'))
        .and_then(|(salt, hash)| Some((decode(salt)?, decode(hash)?)));
    let Some((salt, hash)) = hashed else {
        return false;
    };
    Hmac::<Sha1>::new_from_slice(&salt)
        .is_ok_and(|mac| mac.chain_update(token).verify_slice(&hash).is_ok())
}

fn mentions(names: &str, token: &str) -> bool {
    // O DNS não diferencia maiúsculas, mas o base64 dos nomes cifrados sim.
    let (hashed, plain): (Vec<&str>, Vec<&str>) =
        names.split(',').partition(|n| n.starts_with('|'));
    let plain: Vec<String> = plain.iter().map(|n| n.to_lowercase()).collect();
    hashed.iter().any(|n| hash_matches(n, token))
        || matches_any(plain.iter().map(String::as_str), token)
}

fn line_for(endpoint: &Endpoint, key: &ServerKey) -> String {
    format!("{} {}\n", token(endpoint), key.encoded)
}

fn append(content: &mut String, line: &str) {
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(line);
}

impl ServerKeyStore for KnownHostsFile {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError> {
        let token = token(endpoint);
        let content = self.read()?;
        let entries = content.lines().filter_map(entry);
        entries
            .filter(|e| mentions(e.names, &token))
            .map(|e| {
                PublicKey::from_openssh(&e.key)
                    .and_then(|key| describe(&key))
                    .map_err(|e| failed(format!("entrada inválida em known_hosts: {e}")))
            })
            .collect()
    }

    fn revoked(&self, endpoint: &Endpoint) -> Result<Vec<String>, StoreError> {
        let token = token(endpoint);
        let content = self.read()?;
        let entries = content.lines().filter_map(revoked_entry);
        let found = entries.filter(|e| mentions(e.names, &token));
        Ok(found.map(|e| e.key).collect())
    }

    fn trust(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError> {
        let _guard = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut content = self.read()?;
        append(&mut content, &line_for(endpoint, key));
        self.write(&content)
    }

    fn replace(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError> {
        let _guard = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let token = token(endpoint);
        let mut kept = String::new();
        for line in self.read()?.split_inclusive('\n') {
            let Some(found) = entry(line).filter(|e| mentions(e.names, &token)) else {
                kept.push_str(line);
                continue;
            };
            // A linha pode valer para outros servidores, que continuam com a chave.
            let others: Vec<&str> = found
                .names
                .split(',')
                .filter(|n| !n.eq_ignore_ascii_case(&token) && !hash_matches(n, &token))
                .collect();
            if !others.is_empty() {
                kept.push_str(&line.replacen(found.names, &others.join(","), 1));
            }
        }
        append(&mut kept, &line_for(endpoint, key));
        self.write(&kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const B: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";
    const HASHED: &str = "|1|O33ESRMWPVkMYIwJ1Uw+n877jTo=|nuuC5vEqXlEZ/8BXQR7m619W6Ak= ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";

    fn key(line: &str) -> ServerKey {
        describe(&PublicKey::from_openssh(line).unwrap()).unwrap()
    }

    fn at(address: &str, port: u16) -> Endpoint {
        Endpoint::new(address, port).unwrap()
    }

    fn store(content: &str) -> (tempfile::TempDir, KnownHostsFile) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("known_hosts");
        std::fs::write(&path, content).unwrap();
        (dir, KnownHostsFile::new(path))
    }

    #[test]
    fn remembers_a_trusted_server_per_port() {
        let dir = tempfile::tempdir().unwrap();
        let store = KnownHostsFile::new(dir.path().join(".ssh/known_hosts"));
        assert!(store.recorded(&at("exemplo.com", 2222)).unwrap().is_empty());
        store.trust(&at("exemplo.com", 2222), &key(A)).unwrap();
        assert_eq!(store.recorded(&at("exemplo.com", 2222)).unwrap(), [key(A)]);
        assert!(store.recorded(&at("exemplo.com", 22)).unwrap().is_empty());
    }

    #[test]
    fn reads_what_openssh_writes() {
        let (_dir, store) = store(&format!(
            "# comentário\n\n@revoked mau {A}\nWeb,10.0.0.1\t{A} eu@casa\n*.casa,!nas.casa {B}\n{HASHED}\n"
        ));
        assert_eq!(store.recorded(&at("web", 22)).unwrap(), [key(A)]);
        assert_eq!(store.recorded(&at("10.0.0.1", 22)).unwrap(), [key(A)]);
        assert_eq!(store.recorded(&at("pi.casa", 22)).unwrap(), [key(B)]);
        assert!(store.recorded(&at("nas.casa", 22)).unwrap().is_empty());
        assert_eq!(store.recorded(&at("example.com", 22)).unwrap().len(), 1);
        assert!(store.recorded(&at("mau", 22)).unwrap().is_empty());
    }

    #[test]
    fn finds_revoked_keys() {
        let line = format!("@revoked mau,*.ruim {A} vazou\n");
        let (dir, store) = store(&format!(
            "{line}# @revoked bom {A}\n@cert-authority bom {A}\n"
        ));
        let revoked = |name| store.revoked(&at(name, 22)).unwrap();
        assert!(key(A).is_one_of(&revoked("mau")) && key(A).is_one_of(&revoked("x.ruim")));
        assert!(!key(B).is_one_of(&revoked("mau")));
        assert!(revoked("bom").is_empty());
        // Trocar a chave do servidor não tira a proibição.
        store.replace(&at("mau", 22), &key(B)).unwrap();
        let text = std::fs::read_to_string(dir.path().join("known_hosts")).unwrap();
        assert!(text.starts_with(&line));
    }

    #[test]
    fn replacing_a_key_keeps_every_other_line() {
        let (dir, store) = store(&format!(
            "# topo\nweb,outro {A} c\nweb {A}\n{HASHED}\nterceiro {A}"
        ));
        store.replace(&at("web", 22), &key(B)).unwrap();
        let text = std::fs::read_to_string(dir.path().join("known_hosts")).unwrap();
        assert_eq!(
            text,
            format!("# topo\noutro {A} c\n{HASHED}\nterceiro {A}\nweb {B}\n")
        );
        store.replace(&at("example.com", 22), &key(B)).unwrap();
        assert_eq!(store.recorded(&at("example.com", 22)).unwrap(), [key(B)]);
    }

    #[test]
    fn unreadable_file_is_an_error_not_a_first_connection() {
        let dir = tempfile::tempdir().unwrap();
        // Um diretório no lugar do arquivo não pode ser lido como known_hosts.
        let store = KnownHostsFile::new(dir.path().to_path_buf());
        assert!(store.recorded(&at("exemplo.com", 22)).is_err());
        let (_dir, store) = self::store("web ssh-ed25519 estragada\n");
        assert!(store.recorded(&at("web", 22)).is_err());
    }
}
