//! Arquivo de backup: JSON cifrado com uma senha.

use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sshm_application::backup::{BackupContent, SavedKey};
use sshm_application::ports::{BackupFile, BackupFileError};
use sshm_domain::host::{Host, HostAuth, HostDraft};
use sshm_domain::key::KeyName;
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::snippet::{Snippet, SnippetDraft};
use sshm_domain::tunnel::{Tunnel, TunnelDraft, Way};
use zeroize::Zeroizing;

use crate::files;
use crate::sealed_box::BoxKey;

/// Identifica o tipo e a versão do arquivo.
const LABEL: &[u8] = b"SSHM-BACKUP-1\n";
const MAX_FILE: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Content {
    hosts: Vec<HostRecord>,
    keys: Vec<KeyRecord>,
    snippets: Vec<SnippetRecord>,
    tunnels: Vec<TunnelRecord>,
    /// À parte, porque uma versão anterior à 1.4.0 os leria como túneis comuns.
    #[serde(default)]
    reverse_tunnels: Vec<ReverseTunnelRecord>,
}

#[derive(Serialize, Deserialize)]
struct HostRecord {
    id: String,
    name: String,
    group: String,
    address: String,
    port: u16,
    user: String,
    /// Ausente quando o host entra com senha.
    key: Option<String>,
    snippet: Option<String>,
    os: Option<String>,
    last_connected: Option<i64>,
    /// As pastas não existem nos backups de versões anteriores à 1.4.0.
    #[serde(default)]
    folder: String,
    #[serde(default)]
    favorites: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct KeyRecord {
    name: String,
    private: Zeroizing<String>,
    public: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SnippetRecord {
    id: String,
    name: String,
    command: String,
}

#[derive(Serialize, Deserialize)]
struct TunnelRecord {
    id: String,
    name: String,
    local_port: u16,
    host: String,
    destination: String,
}

#[derive(Serialize, Deserialize)]
struct ReverseTunnelRecord {
    id: String,
    name: String,
    local_port: u16,
    host: String,
    server_port: u16,
}

impl From<&BackupContent> for Content {
    fn from(content: &BackupContent) -> Self {
        let hosts = content.hosts.iter().map(|h| HostRecord {
            id: h.id.clone(),
            name: h.details.name.clone(),
            group: h.details.group.clone(),
            address: h.details.address.clone(),
            port: h.details.port,
            user: h.details.user.clone(),
            key: match &h.details.auth {
                HostAuth::Password => None,
                HostAuth::Key(name) => Some(name.as_str().to_owned()),
            },
            snippet: h.details.snippet.clone(),
            os: h.os.map(|os| os.name().to_owned()),
            last_connected: h.last_connected,
            folder: h.details.folder.clone(),
            favorites: h.favorites.clone(),
        });
        let keys = content.keys.iter().map(|k| KeyRecord {
            name: k.name.clone(),
            private: Zeroizing::new(k.private.expose().to_owned()),
            public: k.public.clone(),
        });
        let snippets = content.snippets.iter().map(|s| SnippetRecord {
            id: s.id.clone(),
            name: s.details.name.clone(),
            command: s.details.command.clone(),
        });
        let (mut tunnels, mut reverse_tunnels) = (Vec::new(), Vec::new());
        for Tunnel { id, details, .. } in &content.tunnels {
            let (id, name, host) = (id.clone(), details.name.clone(), details.host.clone());
            let local_port = details.local_port;
            match &details.way {
                Way::Local { destination } => tunnels.push(TunnelRecord {
                    id,
                    name,
                    local_port,
                    host,
                    destination: destination.to_string(),
                }),
                Way::Reverse { server_port } => reverse_tunnels.push(ReverseTunnelRecord {
                    id,
                    name,
                    local_port,
                    host,
                    server_port: *server_port,
                }),
            }
        }
        Self {
            hosts: hosts.collect(),
            keys: keys.collect(),
            snippets: snippets.collect(),
            tunnels,
            reverse_tunnels,
        }
    }
}

impl From<Content> for BackupContent {
    fn from(content: Content) -> Self {
        let hosts = content.hosts.into_iter().map(|h| Host {
            id: h.id,
            details: HostDraft {
                name: h.name,
                group: h.group,
                address: h.address,
                port: h.port,
                user: h.user,
                auth: h
                    .key
                    .and_then(|name| KeyName::existing(&name))
                    .map_or(HostAuth::Password, HostAuth::Key),
                snippet: h.snippet,
                folder: h.folder,
            },
            os: h.os.and_then(|name| Os::from_name(&name)),
            last_connected: h.last_connected,
            favorites: h.favorites,
        });
        let keys = content.keys.into_iter().map(|k| SavedKey {
            name: k.name,
            private: Secret::new(k.private.as_str()),
            public: k.public,
        });
        let snippets = content.snippets.into_iter().map(|s| Snippet {
            id: s.id,
            details: SnippetDraft {
                name: s.name,
                command: s.command,
            },
        });
        let tunnel = |id, name, local_port, host, way| Tunnel {
            id,
            details: TunnelDraft {
                name,
                local_port,
                host,
                way,
            },
            // O aviso é lido em cada computador, porque o que fica exposto é outro.
            acknowledged: false,
        };
        let tunnels = content.tunnels.into_iter().filter_map(|t| {
            let destination = t.destination.parse().ok()?;
            let way = Way::Local { destination };
            Some(tunnel(t.id, t.name, t.local_port, t.host, way))
        });
        let reverse = content.reverse_tunnels.into_iter().map(|t| {
            let way = Way::Reverse {
                server_port: t.server_port,
            };
            tunnel(t.id, t.name, t.local_port, t.host, way)
        });
        Self {
            hosts: hosts.collect(),
            keys: keys.collect(),
            snippets: snippets.collect(),
            tunnels: tunnels.chain(reverse).collect(),
        }
    }
}

pub struct SealedBackup;

fn failed(error: impl std::fmt::Display) -> BackupFileError {
    BackupFileError::Failed(error.to_string())
}

impl BackupFile for SealedBackup {
    fn write(
        &self,
        path: &Path,
        password: &Secret,
        content: &BackupContent,
    ) -> Result<(), BackupFileError> {
        let json = Zeroizing::new(serde_json::to_vec(&Content::from(content)).map_err(failed)?);
        let sealed = BoxKey::create(password)
            .and_then(|key| key.seal(LABEL, &json))
            .map_err(failed)?;
        files::replace(path, &sealed).map_err(failed)
    }

    fn read(&self, path: &Path, password: &Secret) -> Result<BackupContent, BackupFileError> {
        let mut sealed = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(MAX_FILE).read_to_end(&mut sealed))
            .map_err(failed)?;
        if !sealed.starts_with(LABEL) {
            return Err(BackupFileError::NotABackup);
        }
        let (_, json) = BoxKey::open(password, LABEL, &sealed)
            .map_err(failed)?
            .ok_or(BackupFileError::WrongPassword)?;
        let content: Content =
            serde_json::from_slice(&json).map_err(|_| BackupFileError::NotABackup)?;
        Ok(content.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> BackupContent {
        BackupContent {
            hosts: vec![Host {
                id: "h1".into(),
                details: HostDraft {
                    name: "Produção".into(),
                    group: "Trabalho".into(),
                    address: "exemplo.com".into(),
                    port: 2222,
                    user: "deploy".into(),
                    auth: HostAuth::Key(KeyName::new("trabalho").unwrap()),
                    snippet: Some("s1".into()),
                    folder: "/var/www".into(),
                },
                os: Some(Os::Debian),
                last_connected: Some(10),
                favorites: vec!["/etc/nginx".into()],
            }],
            keys: vec![SavedKey {
                name: "trabalho".into(),
                private: Secret::new("conteúdo da chave"),
                public: Some("ssh-ed25519 AAAA trabalho".into()),
            }],
            snippets: vec![Snippet {
                id: "s1".into(),
                details: SnippetDraft {
                    name: "Disco".into(),
                    command: "df -h\ndu -s".into(),
                },
            }],
            tunnels: vec![
                Tunnel {
                    id: "t1".into(),
                    details: TunnelDraft {
                        name: "Banco".into(),
                        local_port: 5433,
                        host: "h1".into(),
                        way: Way::Local {
                            destination: "[::1]:5432".parse().unwrap(),
                        },
                    },
                    acknowledged: false,
                },
                Tunnel {
                    id: "t2".into(),
                    details: TunnelDraft {
                        name: "Site".into(),
                        local_port: 3000,
                        host: "h1".into(),
                        way: Way::Reverse { server_port: 8080 },
                    },
                    acknowledged: false,
                },
            ],
        }
    }

    /// A 1.3.2 só conhece `tunnels`, e um reverso ali viraria um túnel comum.
    #[test]
    fn keeps_reverse_tunnels_apart() {
        let json = serde_json::to_value(Content::from(&content())).unwrap();
        assert_eq!(json["tunnels"].as_array().unwrap().len(), 1);
        assert_eq!(json["tunnels"][0]["name"], "Banco");
        assert_eq!(json["reverse_tunnels"][0]["server_port"], 8080);
    }

    /// Como a 1.3.2 os grava.
    #[test]
    fn opens_backups_of_older_versions() {
        let json = r#"{"hosts":[{"id":"h1","name":"a","group":"","address":"b","port":22,"user":"c",
            "key":null,"snippet":null,"os":null,"last_connected":null}],
            "keys":[],"snippets":[],"tunnels":[]}"#;
        let content: Content = serde_json::from_str(json).unwrap();
        let host = &BackupContent::from(content).hosts[0];
        assert_eq!(
            (host.details.folder.as_str(), host.favorites.len()),
            ("", 0)
        );
    }

    #[test]
    fn comes_back_the_same_and_only_with_the_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.sshmanager");
        let (password, saved) = (Secret::new("senha do backup"), content());
        SealedBackup.write(&path, &password, &saved).unwrap();

        let bytes = std::fs::read(&path).unwrap();
        for text in ["exemplo.com", "conte", "df -h"] {
            assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()));
        }
        let read = SealedBackup.read(&path, &password).unwrap();
        assert_eq!(read.hosts, saved.hosts);
        assert_eq!(read.snippets, saved.snippets);
        assert_eq!(read.tunnels, saved.tunnels);
        assert_eq!(read.keys[0].private.expose(), "conteúdo da chave");
        assert_eq!(read.keys[0].public, saved.keys[0].public);

        assert!(matches!(
            SealedBackup.read(&path, &Secret::new("outra")),
            Err(BackupFileError::WrongPassword)
        ));
        std::fs::write(&path, "qualquer coisa").unwrap();
        assert!(matches!(
            SealedBackup.read(&path, &password),
            Err(BackupFileError::NotABackup)
        ));
    }
}
