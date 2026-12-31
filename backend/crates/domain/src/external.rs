//! Conexões SSH abertas por outros programas: o que conta como uma, e para onde ela vai.

use std::fmt;
use std::net::IpAddr;

use crate::host::Host;
use crate::target::Endpoint;

pub const SSH_PORT: u16 = 22;

/// Opções que vêm seguidas de um valor. O valor não pode ser confundido com o servidor: no
/// `plink`, ele pode ser uma senha.
const OPENSSH_VALUES: &str = "BbcDEeFIiJLlmOoPpQRSWw";
const PUTTY_VALUES: [&str; 20] = [
    "-P",
    "-l",
    "-pw",
    "-pwfile",
    "-i",
    "-load",
    "-L",
    "-R",
    "-D",
    "-m",
    "-nc",
    "-hostkey",
    "-proxycmd",
    "-sercfg",
    "-sessionlog",
    "-sshlog",
    "-sshrawlog",
    "-cert",
    "-loghost",
    "-restrict-acl-file",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshClient {
    OpenSsh,
    /// `plink`, no terminal.
    Plink,
    /// Tem janela própria.
    Putty,
}

impl SshClient {
    /// Pelo nome do executável, com ou sem `.exe`.
    pub fn of(program: &str) -> Option<Self> {
        match stem(program).as_str() {
            "ssh" => Some(Self::OpenSsh),
            "plink" => Some(Self::Plink),
            "putty" => Some(Self::Putty),
            _ => None,
        }
    }
}

fn stem(program: &str) -> String {
    let name = program.to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

/// Servidor e agente de SSH não são conexões abertas por este computador.
pub fn is_ssh_service(program: &str) -> bool {
    let name = stem(program);
    name.starts_with("sshd") || name == "ssh-agent" || name == "pageant"
}

/// Para onde um programa conectou, até onde se sabe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshDestination {
    pub user: Option<String>,
    /// Endereço ou, no `ssh`, um apelido do arquivo de configuração.
    pub address: String,
    /// `None` quando não foi dita: um apelido pode ter outra que não a 22.
    pub port: Option<u16>,
}

impl fmt::Display for SshDestination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(user) = &self.user {
            write!(f, "{user}@")?;
        }
        match self.port.filter(|p| *p != SSH_PORT) {
            Some(port) if self.address.contains(':') => write!(f, "[{}]:{port}", self.address),
            Some(port) => write!(f, "{}:{port}", self.address),
            None => f.write_str(&self.address),
        }
    }
}

impl SshDestination {
    /// Lê os argumentos de um cliente, sem o nome do programa.
    pub fn from_arguments(client: SshClient, arguments: &[String]) -> Option<Self> {
        let mut found = Found::default();
        let mut rest = arguments.iter().map(String::as_str);
        match client {
            SshClient::OpenSsh => found.read_openssh(&mut rest),
            SshClient::Plink | SshClient::Putty => found.read_putty(&mut rest),
        }
        found.finish()
    }

    /// Diz se é o servidor de um host cadastrado.
    pub fn is(&self, host: &Host) -> bool {
        let details = &host.details;
        let same = |text: &str| !text.is_empty() && text.eq_ignore_ascii_case(&self.address);
        // Hosts importados de `~/.ssh` têm o apelido como nome.
        (same(&details.address) || same(&details.name))
            && self.port.is_none_or(|p| p == details.port)
            && (details.user.is_empty() || self.user.as_ref().is_none_or(|u| *u == details.user))
    }
}

/// Diz se um host cadastrado tem este endereço de rede.
pub fn is_at(host: &Host, ip: IpAddr, port: u16) -> bool {
    host.details.port == port && host.details.address.parse() == Ok(ip)
}

#[derive(Default)]
struct Found<'a> {
    target: Option<&'a str>,
    user: Option<&'a str>,
    port: Option<&'a str>,
}

impl<'a> Found<'a> {
    fn read_openssh(&mut self, rest: &mut impl Iterator<Item = &'a str>) {
        while let Some(argument) = rest.next() {
            let Some(letters) = argument.strip_prefix('-').filter(|l| !l.is_empty()) else {
                // Depois do servidor, o que não é opção é o comando a executar.
                if self.target.is_some() {
                    return;
                }
                self.target = Some(argument);
                continue;
            };
            // Letras sem valor podem vir juntas, e a última pode trazer o seu: `-tp2222`.
            let Some(at) = letters.find(|c| OPENSSH_VALUES.contains(c)) else {
                continue;
            };
            let glued = &letters[at + 1..];
            let value = if glued.is_empty() {
                rest.next()
            } else {
                Some(glued)
            };
            match letters.as_bytes()[at] {
                b'p' => self.port = self.port.or(value),
                b'l' => self.user = self.user.or(value),
                b'o' => {
                    let option = value.and_then(|v| v.split_once(['=', ' ']));
                    match option.map(|(name, v)| (name.trim().to_lowercase(), v.trim())) {
                        Some((name, v)) if name == "port" => self.port = self.port.or(Some(v)),
                        Some((name, v)) if name == "user" => self.user = self.user.or(Some(v)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn read_putty(&mut self, rest: &mut impl Iterator<Item = &'a str>) {
        while let Some(argument) = rest.next() {
            if argument.starts_with('-') {
                let value = PUTTY_VALUES
                    .contains(&argument)
                    .then(|| rest.next())
                    .flatten();
                match argument {
                    "-P" => self.port = value,
                    "-l" => self.user = value,
                    _ => {}
                }
            } else if self.target.is_none() {
                self.target = Some(argument);
            } else {
                // O PuTTY aceita a porta logo depois do servidor. No plink, é o comando.
                self.port = self.port.or(Some(argument));
                return;
            }
        }
    }

    fn finish(self) -> Option<SshDestination> {
        let target = self.target?;
        let (target, is_url) = match target.strip_prefix("ssh://") {
            Some(rest) => (rest.trim_end_matches('/'), true),
            None => (target, false),
        };
        let (user, address) = match target.rsplit_once('@') {
            Some((user, address)) => (Some(user), address),
            None => (None, target),
        };
        let (address, port) = match address.rsplit_once(':') {
            Some((name, port)) if is_url && !port.ends_with(']') => (name, Some(port)),
            _ => (address, None),
        };
        let port = self.port.or(port).and_then(|p| p.parse().ok());
        // Só passa o que pode ser um endereço.
        let endpoint = Endpoint::new(address, port.unwrap_or(SSH_PORT)).ok()?;
        // Uma senha pode vir junto do usuário em um endereço da web: `ssh://ana:senha@srv`.
        let user = user.or(self.user).and_then(|u| u.split([':', ';']).next());
        Some(SshDestination {
            user: user.filter(|u| !u.is_empty()).map(str::to_owned),
            address: endpoint.address().to_owned(),
            port,
        })
    }
}

/// Terminais, shells e partes do sistema: abrem o `ssh`, mas dizer isso não ajuda ninguém.
const PLUMBING: [&str; 38] = [
    "bash",
    "zsh",
    "sh",
    "dash",
    "fish",
    "nu",
    "cmd",
    "powershell",
    "pwsh",
    "conhost",
    "openconsole",
    "windowsterminal",
    "wt",
    "mintty",
    "explorer",
    "svchost",
    "services",
    "systemd",
    "init",
    "login",
    "sudo",
    "su",
    "env",
    "nohup",
    "setsid",
    "timeout",
    "tmux",
    "screen",
    "gnome-shell",
    "gnome-terminal-",
    "gnome-terminal-server",
    "konsole",
    "xterm",
    "kitty",
    "alacritty",
    "ptyxis",
    "kgx",
    "winlogon",
];

/// Nome de quem abriu, do mais próximo ao mais distante. `None` se foi o usuário, no terminal.
pub fn opener<'a>(ancestors: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let name = ancestors
        .into_iter()
        .find(|name| !PLUMBING.contains(&stem(name).as_str()))?;
    Some(program_name(name))
}

/// Nome de um programa para mostrar.
pub fn program_name(file: &str) -> String {
    match stem(file).as_str() {
        "code" => "VS Code".to_owned(),
        "putty" => "PuTTY".to_owned(),
        "winscp" => "WinSCP".to_owned(),
        "filezilla" => "FileZilla".to_owned(),
        name => {
            // Sem a extensão, mas com as maiúsculas do arquivo.
            file.get(..name.len()).unwrap_or(name).to_owned()
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::host::{HostAuth, HostDraft};

    fn read(client: SshClient, line: &str) -> Option<String> {
        let arguments: Vec<_> = line.split(' ').map(str::to_owned).collect();
        SshDestination::from_arguments(client, &arguments).map(|d| d.to_string())
    }

    #[test]
    fn reads_openssh_arguments() {
        let read = |line| read(SshClient::OpenSsh, line).unwrap();
        assert_eq!(read("ana@srv"), "ana@srv");
        assert_eq!(
            read("-i /chave -p 2222 -l ana srv uptime -p 9"),
            "ana@srv:2222"
        );
        assert_eq!(read("-tp2222 srv"), "srv:2222");
        assert_eq!(read("srv -p 2222 ls outro"), "srv:2222");
        assert_eq!(read("-o Port=2022 -oUser=bia -N srv"), "bia@srv:2022");
        assert_eq!(read("-T -D 9000 -L 80:x:80 srv bash"), "srv");
        assert_eq!(read("ssh://ana@srv:2222/"), "ana@srv:2222");
        assert_eq!(read("-p 2222 ana@fe80::1%eth0"), "ana@[fe80::1%eth0]:2222");
        assert_eq!(read("ssh://[2001:db8::1]"), "2001:db8::1");
        assert_eq!(read("-p 22 srv"), "srv");
    }

    #[test]
    fn never_shows_a_password() {
        let read = |line| read(SshClient::Plink, line);
        assert_eq!(
            read("-ssh -pw segredo -P 2222 ana@srv ls").unwrap(),
            "ana@srv:2222"
        );
        assert_eq!(read("-pw segredo"), None);
        assert_eq!(read("-pwfile segredo"), None);
        let url = super::tests::read(SshClient::OpenSsh, "ssh://ana:segredo@srv");
        assert_eq!(url.unwrap(), "ana@srv");
    }

    #[test]
    fn putty_takes_the_port_after_the_server() {
        assert_eq!(read(SshClient::Putty, "-ssh srv 2222").unwrap(), "srv:2222");
        assert_eq!(read(SshClient::Putty, "-load producao"), None);
        assert_eq!(read(SshClient::OpenSsh, "-V"), None);
    }

    #[test]
    fn tells_clients_from_services() {
        assert_eq!(SshClient::of("SSH.EXE"), Some(SshClient::OpenSsh));
        assert_eq!(SshClient::of("ssh-agent"), None);
        assert!(
            ["sshd", "sshd-session.exe", "ssh-agent"]
                .iter()
                .all(|n| is_ssh_service(n))
        );
        assert!(!is_ssh_service("ssh"));
    }

    #[test]
    fn says_who_opened_it() {
        assert_eq!(
            opener(["bash", "Code.exe", "explorer.exe"]).unwrap(),
            "VS Code"
        );
        assert_eq!(opener(["git.exe", "bash.exe"]).unwrap(), "git");
        assert_eq!(
            opener(["pwsh.exe", "WindowsTerminal.exe", "explorer.exe"]),
            None
        );
        assert_eq!(program_name("TermiusApp.exe"), "TermiusApp");
    }

    #[test]
    fn recognizes_a_registered_host() {
        let host = Host {
            id: "1".into(),
            details: HostDraft {
                name: "Produção".into(),
                group: String::new(),
                address: "10.0.0.5".into(),
                port: 2222,
                user: "ana".into(),
                auth: HostAuth::Password,
                snippet: None,
                folder: String::new(),
            },
            os: None,
            last_connected: None,
            favorites: Vec::new(),
        };
        let to = |user: Option<&str>, address: &str, port| SshDestination {
            user: user.map(str::to_owned),
            address: address.into(),
            port,
        };
        assert!(to(None, "10.0.0.5", Some(2222)).is(&host));
        assert!(to(Some("ana"), "10.0.0.5", None).is(&host));
        assert!(!to(Some("bia"), "10.0.0.5", None).is(&host));
        assert!(!to(None, "10.0.0.5", Some(22)).is(&host));
        assert!(is_at(&host, "10.0.0.5".parse().unwrap(), 2222));
        assert!(!is_at(&host, "10.0.0.6".parse().unwrap(), 2222));
    }
}
