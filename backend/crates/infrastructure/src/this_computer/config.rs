//! Leitura do `sshd_config`, com os arquivos que ele inclui.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sshm_domain::pattern::matches_any;
use sshm_domain::server_config::ServerConfig;
use sshm_domain::ssh_config::words;

use super::system;

/// Sem o arquivo, valem os padrões do servidor. No Fedora ele existe, mas só um administrador o lê.
pub fn read() -> ServerConfig {
    let folder = system::config_folder();
    read_in(&folder)
}

fn read_in(folder: &Path) -> ServerConfig {
    let included = |patterns: &str| {
        let files = words(patterns)
            .into_iter()
            .flat_map(|p| included(folder, &p));
        files.map(|f| std::fs::read_to_string(f).ok()).collect()
    };
    match std::fs::read_to_string(folder.join("sshd_config")) {
        Ok(text) => ServerConfig::read(&text, &included),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => system::missing_config().unreadable(),
        Err(_) => system::missing_config(),
    }
}

/// Arquivos de um `Include`, em ordem, como o servidor os lê.
fn included(folder: &Path, pattern: &str) -> Vec<PathBuf> {
    let path = folder.join(pattern);
    let (Some(parent), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return Vec::new();
    };
    if !name.contains(['*', '?']) {
        return if path.exists() { vec![path] } else { vec![] };
    }
    let listed = std::fs::read_dir(parent);
    if matches!(&listed, Err(e) if e.kind() == ErrorKind::PermissionDenied) {
        // Não dá para saber o que há na pasta. Um arquivo que não abre conta como não lido.
        return vec![path];
    }
    let mut found: Vec<PathBuf> = listed
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let file = e.file_name();
            // O curinga não alcança os ocultos.
            file.to_str()
                .is_some_and(|n| !n.starts_with('.') && matches_any([name], n))
        })
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn follows_includes_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let extra = dir.path().join("sshd_config.d");
        std::fs::create_dir(&extra).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write(
            "sshd_config",
            "Include sshd_config.d/*.conf\nPort 22\nPasswordAuthentication yes",
        );
        write(
            "sshd_config.d/50-b.conf",
            "PasswordAuthentication yes\nPort 2200",
        );
        write("sshd_config.d/00-a.conf", "PasswordAuthentication no");
        write("sshd_config.d/.oculto.conf", "Port 1");
        write("sshd_config.d/outro.txt", "Port 2");
        let config = read_in(dir.path());
        assert_eq!(config.allows_passwords(false), Some(false));
        assert_eq!(config.ports(), [2200, 22]);
    }

    /// Um administrador lê tudo, então o teste não vale para ele.
    #[cfg(unix)]
    #[test]
    fn does_not_assume_what_it_cannot_read() {
        use std::os::unix::fs::PermissionsExt;
        if system::is_administrator() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let (main, extra) = (
            dir.path().join("sshd_config"),
            dir.path().join("sshd_config.d"),
        );
        let close = |path: &Path| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
        };
        std::fs::create_dir(&extra).unwrap();
        std::fs::write(&main, "Include sshd_config.d/*.conf\nPort 2200").unwrap();
        close(&extra);
        let config = read_in(dir.path());
        assert_eq!(config.allows_passwords(true), None);
        assert_eq!(
            (config.ports(), config.guesses_ports()),
            (vec![2200], false)
        );
        close(&main);
        assert!(read_in(dir.path()).guesses_ports());
        std::fs::set_permissions(&extra, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}
