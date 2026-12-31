//! O servidor SSH deste computador, lido e controlado pelas ferramentas do próprio sistema.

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
    AuthorizedKey, Incoming, LocalServer, ProcessId, ServerError, ServerStatus,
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
        Ok(ServerStatus {
            manageable: service.manageable,
            installed,
            running: service.running,
            automatic: service.automatic,
            firewall: system::firewall(&ports),
            passwords: installed
                .then(|| config.allows_passwords(cfg!(not(windows))))
                .flatten(),
            keys_protected: self.keys_file(&config).is_ok_and(|f| f.is_protected()),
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

    fn incoming(&self) -> Result<Vec<Incoming>, ServerError> {
        self.connections.list(&config::read().ports())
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
