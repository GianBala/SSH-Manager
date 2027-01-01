//! O servidor SSH deste computador, lido e controlado pelas ferramentas do próprio sistema.

mod activity;
mod config;
pub mod elevation;
mod incoming;
mod keys_file;
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(windows), path = "linux.rs")]
mod system;
mod tasks;

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sshm_application::ports::{
    AuthorizedKey, Firewall, Incoming, LocalServer, ProcessId, ServerError, ServerStatus,
};
use sshm_domain::server_config::ServerConfig;
use sshm_domain::this_computer::Address;
use sysinfo::Networks;

use keys_file::KeysFile;

pub struct SystemServer {
    /// A pasta `.ssh` do usuário.
    folder: PathBuf,
    connections: incoming::Connections,
}

impl SystemServer {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            connections: incoming::Connections::default(),
        }
    }

    /// O arquivo de chaves que o servidor consulta para a conta em uso.
    fn keys_file(&self, config: &ServerConfig) -> Result<KeysFile, ServerError> {
        if let Some(file) = system::protected_keys(config) {
            return Ok(file);
        }
        match config.unusual_key_file() {
            Some(files) => Err(ServerError::KeysElsewhere(files.to_owned())),
            None => Ok(KeysFile::own(self.folder.join("authorized_keys"))),
        }
    }

    /// Onde mais há chaves que entram nesta conta.
    fn other_keys(&self, config: &ServerConfig) -> Vec<String> {
        // Uma conta de administrador do Windows só usa o arquivo dos administradores.
        let files = if system::protected_keys(config).is_none() {
            config.key_files()
        } else {
            Vec::new()
        };
        let usual = self.folder.join("authorized_keys");
        let mut found: Vec<String> = Vec::new();
        for path in files.iter().map(|f| self.expand(f)) {
            let shown = path.display().to_string();
            // Um arquivo que não pode ser lido também pode ter chaves.
            let has_keys = || match KeysFile::own(path.clone()).list() {
                Ok(keys) => keys.iter().any(|k| k.active),
                Err(_) => true,
            };
            if path != usual && !found.contains(&shown) && has_keys() {
                found.push(shown);
            }
        }
        if config.keys_commands().any(gives_keys) {
            found.push("AuthorizedKeysCommand".into());
        }
        found
    }

    /// O caminho de um `AuthorizedKeysFile` para a conta em uso.
    fn expand(&self, file: &str) -> PathBuf {
        let home = self.folder.parent().unwrap_or(&self.folder);
        let own = file.strip_prefix("%h/").unwrap_or(file);
        if let Some(name) = own.strip_prefix(".ssh/") {
            return self.folder.join(name);
        }
        let file = own.replace("%u", &user()).replace("%%", "%");
        home.join(file.replace("%h", &home.to_string_lossy()))
    }

    fn own_keys(&self) -> Result<KeysFile, ServerError> {
        let file = self.keys_file(&config::read())?;
        if file.is_protected() {
            return Err(ServerError::Protected);
        }
        Ok(file)
    }
}

impl LocalServer for SystemServer {
    fn status(&self) -> Result<ServerStatus, ServerError> {
        let config = config::read();
        let service = system::service();
        let ports = config.ports();
        let installed = service.installed;
        let firewall = system::firewall(&ports);
        Ok(ServerStatus {
            manageable: service.manageable,
            installed,
            running: service.running,
            automatic: service.automatic,
            // Só quando muda a resposta, porque perguntar ao Windows é lento.
            on_blocked_public: service.running
                && firewall == Firewall::Private
                && system::is_on_public_network(),
            firewall,
            passwords: installed
                .then(|| config.allows_passwords(cfg!(not(windows))))
                .flatten(),
            password_exceptions: config.allows_password_exceptions(cfg!(not(windows))),
            other_keys: if installed {
                self.other_keys(&config)
            } else {
                Vec::new()
            },
            keys_protected: self.keys_file(&config).is_ok_and(|f| f.is_protected()),
            ports_guessed: config.guesses_ports(),
            ports,
        })
    }

    fn addresses(&self) -> Vec<Address> {
        let networks = Networks::new_with_refreshed_list();
        let mut found: Vec<Address> = networks
            .iter()
            .flat_map(|(name, data)| data.ip_networks().iter().map(move |n| (name, n.addr)))
            .filter_map(|(name, ip)| Address::new(name, ip))
            .collect();
        // A rede de casa costuma ser a que interessa; as de VPN vêm depois.
        let is_home = |a: &Address| matches!(a.ip, std::net::IpAddr::V4(ip) if ip.is_private());
        found.sort_by(|a, b| {
            let key = |a: &Address| (!is_home(a), a.network.clone(), a.ip);
            key(a).cmp(&key(b))
        });
        found.dedup();
        found
    }

    fn user(&self) -> String {
        user()
    }

    fn incoming(&self, seen: &[u16]) -> Result<Vec<Incoming>, ServerError> {
        self.connections.list(&config::read().ports_or(seen))
    }

    fn end(&self, id: ProcessId) -> Result<(), ServerError> {
        incoming::end_own(id)
    }

    fn keys(&self) -> Result<Vec<AuthorizedKey>, ServerError> {
        self.own_keys()?.list()
    }

    fn authorize(&self, line: &str) -> Result<(), ServerError> {
        self.own_keys()?.authorize(line)
    }

    fn revoke(&self, line: &str) -> Result<(), ServerError> {
        self.own_keys()?.revoke(line)
    }

    fn set_limits(&self, line: &str, options: &str) -> Result<(), ServerError> {
        self.own_keys()?.set_limits(line, options)
    }

    fn set_active(&self, line: &str, active: bool) -> Result<(), ServerError> {
        self.own_keys()?.set_active(line, active)
    }

    fn read_public(&self, path: &Path) -> Result<String, ServerError> {
        // Uma chave tem poucos kB. O limite é para um arquivo escolhido por engano.
        const MAX_SIZE: u64 = 64 * 1024;
        let failed = |e: io::Error| ServerError::File(e.to_string());
        let mut bytes = Vec::new();
        let file = std::fs::File::open(path).map_err(failed)?;
        file.take(MAX_SIZE)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// O systemd põe o `userdbctl` na configuração de toda instalação, e ele quase nunca tem uma chave a
/// dar. Perguntar a ele evita um aviso que apareceria para todos; os demais só o servidor executa.
fn gives_keys(command: &str) -> bool {
    let words: Vec<&str> = command.split_whitespace().collect();
    let ["/usr/bin/userdbctl", "ssh-authorized-keys", "%u"] = words.as_slice() else {
        return true;
    };
    run(Command::new(words[0]).args([words[1], &user()])).is_ok_and(|keys| !keys.trim().is_empty())
}

fn user() -> String {
    std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default()
}

/// Executa uma ferramenta do sistema, sem janela, e devolve o que ela escreveu. Se ela falhar, o
/// erro é a última coisa que ela disse.
fn run(command: &mut Command) -> Result<String, String> {
    run_choosing(command, |lines| lines.next_back())
}

/// Como [`run`], para as ferramentas que dizem primeiro o motivo da falha.
fn run_checking(command: &mut Command) -> Result<String, String> {
    run_choosing(command, |lines| lines.next())
}

type Lines<'a> = dyn DoubleEndedIterator<Item = &'a str> + 'a;

fn run_choosing(
    command: &mut Command,
    choose: impl for<'a> Fn(&mut Lines<'a>) -> Option<&'a str>,
) -> Result<String, String> {
    // Sem isto, as respostas viriam no idioma do sistema.
    command.env("LC_ALL", "C").stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|e| {
        let name = Path::new(command.get_program());
        format!("{}: {e}", name.display())
    })?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(text);
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    let reason = |text: &str| {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        choose(&mut lines).map(str::to_owned)
    };
    Err(reason(&errors)
        .or_else(|| reason(&text))
        .unwrap_or_else(|| output.status.to_string()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ ana\n";

    #[test]
    fn finds_keys_the_list_does_not_show() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".ssh");
        std::fs::create_dir(&folder).unwrap();
        let server = SystemServer::new(folder.clone());
        let read = |text: &str| ServerConfig::read(text, &|_: &str| vec![]);
        let other = |text: &str| server.other_keys(&read(text));
        std::fs::write(folder.join("authorized_keys"), KEY).unwrap();
        assert_eq!(other(""), [""; 0]);

        // O segundo arquivo só importa se tiver uma chave que entra.
        let second = folder.join("authorized_keys2");
        std::fs::write(&second, format!("# nada\n# SSH Manager, desativada: {KEY}")).unwrap();
        assert_eq!(other(""), [""; 0]);
        std::fs::write(&second, KEY).unwrap();
        assert_eq!(other(""), [second.display().to_string()]);
        assert_eq!(other("AuthorizedKeysFile .ssh/authorized_keys"), [""; 0]);

        let systemd = "AuthorizedKeysFile .ssh/authorized_keys\n\
                       AuthorizedKeysCommand /usr/bin/userdbctl ssh-authorized-keys %u\n";
        assert_eq!(other(systemd), [""; 0]);
        let chained = systemd.replace("%u", "%u --chain /bin/x");
        assert_eq!(other(&chained), ["AuthorizedKeysCommand"]);

        let extra = home.path().join("extra");
        std::fs::write(&extra, KEY).unwrap();
        let text = "AuthorizedKeysFile %h/.ssh/authorized_keys\nAuthorizedKeysCommand none\n\
                    Match User ana\nAuthorizedKeysFile %h/extra\nAuthorizedKeysCommand /bin/x\n";
        let found = [extra.display().to_string(), "AuthorizedKeysCommand".into()];
        assert_eq!(other(text), found);
    }
}
