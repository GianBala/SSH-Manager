//! O que uma chave autorizada pode fazer: as opções no começo da linha dela no `authorized_keys`.

use std::net::IpAddr;

use thiserror::Error;

/// Destino que nunca existe. Listar só um sentido dos túneis deixaria o outro livre.
const NOWHERE: &str = "bloqueado.invalid:1";
const FILES: &str = "internal-sftp";
const READ_ONLY: &str = "internal-sftp -R";
/// Quem só usa túneis não abre uma sessão. Se abrir, ela termina na hora.
const NO_SESSION: &str = "exit 1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// Terminal, comandos e arquivos.
    Full,
    Files,
    ReadOnly,
    Tunnels,
    Command {
        line: String,
        terminal: bool,
    },
}

/// Valem no acesso completo e em "só túneis". Nos demais, não há túneis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tunnels {
    All,
    Closed,
    Only {
        /// Até onde o túnel pode ir, como `localhost:5432`.
        open: Vec<String>,
        /// Portas que o túnel pode abrir neste computador.
        listen: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLimits {
    pub access: Access,
    pub tunnels: Tunnels,
    /// IPs e redes de onde a chave entra. Vazio é qualquer lugar.
    pub from: Vec<String>,
    /// O último dia em que ela entra.
    pub until: Option<Day>,
    /// Estes três só valem no acesso completo.
    pub agent: bool,
    pub x11: bool,
    pub user_rc: bool,
    /// Exige o PIN ou a biometria da chave física.
    pub verify: bool,
    /// Opções mantidas como estão.
    pub others: Vec<String>,
}

impl Default for KeyLimits {
    fn default() -> Self {
        Self {
            access: Access::Full,
            tunnels: Tunnels::All,
            from: Vec::new(),
            until: None,
            agent: true,
            x11: true,
            user_rc: true,
            verify: false,
            others: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LimitError {
    #[error("“{0}” não é um IP nem uma rede, como 192.168.0.0/24")]
    Origin(String),
    #[error("“{0}” não é um destino; escreva endereço:porta, como localhost:5432")]
    Destination(String),
    #[error("“{0}” não é uma porta; escreva só o número dela, como 8080")]
    Listen(String),
    #[error("escreva pelo menos um destino ou uma porta para os túneis")]
    NoTunnel,
    #[error("escreva o comando que a chave pode executar")]
    NoCommand,
    #[error("o comando precisa caber em uma linha e não pode terminar com barra invertida")]
    Command,
    #[error("essa data não existe")]
    Day,
    #[error("os limites desta chave foram escritos de um jeito que o aplicativo não edita")]
    NotUnderstood,
}

impl KeyLimits {
    /// `None` se a combinação não couber no que o aplicativo mostra. Ela então não é editada.
    pub fn read(options: Option<&str>) -> Option<Self> {
        let mut limits = Self::default();
        let mut command = None;
        let (mut ports, mut terminal) = (true, true);
        let (mut open, mut listen) = (Vec::new(), Vec::new());
        // A ordem importa: `restrict` fecha tudo, e o que vem depois reabre.
        for option in split(options.unwrap_or_default())? {
            let (name, value) = match option.split_once('=') {
                Some((name, value)) => (name, Some(unquote(value)?)),
                None => (option, None),
            };
            match (name.to_ascii_lowercase().as_str(), value) {
                ("restrict", None) => {
                    (ports, terminal) = (false, false);
                    (limits.agent, limits.x11, limits.user_rc) = (false, false, false);
                }
                ("port-forwarding", None) => ports = true,
                ("no-port-forwarding", None) => ports = false,
                ("pty", None) => terminal = true,
                ("no-pty", None) => terminal = false,
                ("agent-forwarding", None) => limits.agent = true,
                ("no-agent-forwarding", None) => limits.agent = false,
                ("x11-forwarding", None) => limits.x11 = true,
                ("no-x11-forwarding", None) => limits.x11 = false,
                ("user-rc", None) => limits.user_rc = true,
                ("no-user-rc", None) => limits.user_rc = false,
                ("verify-required", None) => limits.verify = true,
                ("no-verify-required", None) => limits.verify = false,
                ("command", Some(value)) if command.is_none() => command = Some(value),
                ("from", Some(value)) if limits.from.is_empty() => {
                    let origins = value.split(',').map(|o| origin(o.trim()).ok());
                    limits.from = origins.collect::<Option<_>>()?;
                }
                ("expiry-time", Some(value)) if limits.until.is_none() => {
                    limits.until = Some(Day::before_stamp(&value)?);
                }
                ("permitopen", Some(value)) => open.push(value),
                ("permitlisten", Some(value)) => listen.push(value),
                // Repetidas, ou com um valor que não deveriam ter: o servidor recusaria a linha.
                ("command" | "from" | "expiry-time" | "restrict" | "pty", _) => return None,
                _ => limits.others.push(option.to_owned()),
            }
        }
        limits.tunnels = match (ports, open.is_empty(), listen.is_empty()) {
            (false, true, true) => Tunnels::Closed,
            (true, true, true) => Tunnels::All,
            (true, false, false) => {
                let real = |list: Vec<String>, check: fn(&str) -> Result<String, LimitError>| {
                    let real = list.iter().filter(|d| *d != NOWHERE);
                    real.map(|d| check(d).ok()).collect::<Option<Vec<_>>>()
                };
                match (real(open, destination)?, real(listen, listener)?) {
                    (open, listen) if open.is_empty() && listen.is_empty() => Tunnels::Closed,
                    (open, listen) => Tunnels::Only { open, listen },
                }
            }
            _ => return None,
        };
        let Some(command) = command else {
            return terminal.then_some(limits);
        };
        if limits.agent || limits.x11 {
            return None;
        }
        (limits.agent, limits.x11, limits.user_rc) = (true, true, true);
        limits.access = match (command.as_str(), &limits.tunnels, terminal) {
            (NO_SESSION, Tunnels::All | Tunnels::Only { .. }, false) => Access::Tunnels,
            (FILES, Tunnels::Closed, false) => Access::Files,
            (READ_ONLY, Tunnels::Closed, false) => Access::ReadOnly,
            (_, Tunnels::Closed, _) => Access::Command {
                line: command,
                terminal,
            },
            _ => return None,
        };
        Some(limits)
    }

    /// As opções para a linha da chave. Vazio é uma chave sem limites.
    pub fn write(&self) -> Result<String, LimitError> {
        let mut options: Vec<String> = Vec::new();
        let mut add = |text: &str| options.push(text.to_owned());
        match &self.access {
            Access::Full => {
                if self.tunnels == Tunnels::Closed {
                    add("no-port-forwarding");
                }
                for (allowed, option) in [
                    (self.agent, "no-agent-forwarding"),
                    (self.x11, "no-X11-forwarding"),
                    (self.user_rc, "no-user-rc"),
                ] {
                    if !allowed {
                        add(option);
                    }
                }
            }
            Access::Tunnels => {
                add("restrict");
                add("port-forwarding");
                add(&quoted("command", NO_SESSION));
                if self.tunnels == Tunnels::Closed {
                    return Err(LimitError::NoTunnel);
                }
            }
            Access::Files => {
                add("restrict");
                add(&quoted("command", FILES));
            }
            Access::ReadOnly => {
                add("restrict");
                add(&quoted("command", READ_ONLY));
            }
            Access::Command { line, terminal } => {
                let line = line.trim();
                if line.is_empty() {
                    return Err(LimitError::NoCommand);
                }
                // A barra final anularia as aspas que fecham o comando.
                if line.ends_with('\\') || line.chars().any(char::is_control) {
                    return Err(LimitError::Command);
                }
                add("restrict");
                if *terminal {
                    add("pty");
                }
                add(&quoted("command", line));
            }
        }
        if let Tunnels::Only { open, listen } = &self.tunnels
            && matches!(self.access, Access::Full | Access::Tunnels)
        {
            if open.is_empty() && listen.is_empty() {
                return Err(LimitError::NoTunnel);
            }
            let mut list =
                |name, items: &[String], check: fn(&str) -> Result<String, LimitError>| {
                    for item in items {
                        options.push(quoted(name, &check(item)?));
                    }
                    if items.is_empty() {
                        options.push(quoted(name, NOWHERE));
                    }
                    Ok(())
                };
            list("permitopen", open, destination)?;
            list("permitlisten", listen, listener)?;
        }
        if !self.from.is_empty() {
            let origins: Result<Vec<_>, _> = self.from.iter().map(|o| origin(o)).collect();
            options.push(quoted("from", &origins?.join(",")));
        }
        if let Some(day) = self.until {
            options.push(quoted("expiry-time", &day.end_stamp()));
        }
        if self.verify {
            options.push("verify-required".into());
        }
        options.extend(self.others.iter().cloned());
        Ok(options.join(","))
    }

    /// Serve para entrar a qualquer momento e de qualquer lugar, com um terminal.
    pub fn is_way_in(&self) -> bool {
        self.access == Access::Full
            && self.from.is_empty()
            && self.until.is_none()
            && self.others.is_empty()
    }
}

fn quoted(name: &str, value: &str) -> String {
    format!("{name}=\"{}\"", value.replace('"', "\\\""))
}

/// Como o servidor, só trata `\"`. As outras barras são parte do texto.
fn unquote(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    Some(inner.replace("\\\"", "\""))
}

/// Separa as opções nas vírgulas fora de aspas. `None` se as aspas não fecharem.
fn split(text: &str) -> Option<Vec<&str>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let (mut quoted, mut before) = (false, ' ');
    let parts = text.split(|c: char| {
        quoted ^= c == '"' && before != '\\';
        before = c;
        c == ',' && !quoted
    });
    let parts: Vec<_> = parts.collect();
    (!quoted && parts.iter().all(|p| !p.is_empty())).then_some(parts)
}

/// Um IP, uma rede ou um padrão como `192.168.1.*`.
fn origin(text: &str) -> Result<String, LimitError> {
    let text = text.trim();
    let error = || LimitError::Origin(text.to_owned());
    if text.contains(['*', '?']) {
        let valid = |c: char| c.is_ascii_hexdigit() || ".:*?".contains(c);
        return if text.chars().all(valid) {
            Ok(text.to_owned())
        } else {
            Err(error())
        };
    }
    let Some((ip, size)) = text.split_once('/') else {
        return text
            .parse::<IpAddr>()
            .map(|ip| ip.to_string())
            .map_err(|_| error());
    };
    let ip: IpAddr = ip.parse().map_err(|_| error())?;
    let size: u32 = size.parse().map_err(|_| error())?;
    // O servidor recusa a rede se sobrar parte de um endereço nela, como em 192.168.0.7/24.
    let network: IpAddr = match ip {
        IpAddr::V4(ip) if size <= 32 => {
            let mask = u32::MAX.checked_shl(32 - size).unwrap_or(0);
            std::net::Ipv4Addr::from(u32::from(ip) & mask).into()
        }
        IpAddr::V6(ip) if size <= 128 => {
            let mask = u128::MAX.checked_shl(128 - size).unwrap_or(0);
            std::net::Ipv6Addr::from(u128::from(ip) & mask).into()
        }
        _ => return Err(error()),
    };
    Ok(format!("{network}/{size}"))
}

fn is_port(text: &str) -> bool {
    text == "*" || text.parse::<u16>().is_ok_and(|port| port > 0)
}

fn is_host(text: &str) -> bool {
    match text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        Some(ip) => ip.parse::<std::net::Ipv6Addr>().is_ok(),
        None => {
            let valid = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
            !text.is_empty() && text.chars().all(valid)
        }
    }
}

fn destination(text: &str) -> Result<String, LimitError> {
    let text = text.trim();
    match text.rsplit_once(':') {
        Some((host, port)) if is_host(host) && is_port(port) => Ok(text.to_owned()),
        _ => Err(LimitError::Destination(text.to_owned())),
    }
}

fn listener(text: &str) -> Result<String, LimitError> {
    let text = text.trim();
    if is_port(text) || destination(text).is_ok() {
        Ok(text.to_owned())
    } else {
        Err(LimitError::Listen(text.to_owned()))
    }
}

// ---------------------------------------------------------------------- dias

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    year: u16,
    month: u8,
    day: u8,
}

fn days_in(year: u16, month: u8) -> u8 {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Day {
    fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        let valid = (1970..=9998).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in(year, month)).contains(&day);
        valid.then_some(Self { year, month, day })
    }

    /// Lê `2027-01-31`.
    pub fn parse(text: &str) -> Result<Self, LimitError> {
        let compact = text.replace('-', "");
        Self::read(&compact)
            .filter(|day| day.to_string() == text)
            .ok_or(LimitError::Day)
    }

    /// Lê `20270131`.
    fn read(text: &str) -> Option<Self> {
        if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::new(
            text[..4].parse().ok()?,
            text[4..6].parse().ok()?,
            text[6..].parse().ok()?,
        )
    }

    /// O servidor recusa a chave a partir desta hora: o começo do dia seguinte.
    fn end_stamp(self) -> String {
        let Self { year, month, day } = self;
        let (year, month, day) = if day < days_in(year, month) {
            (year, month, day + 1)
        } else if month < 12 {
            (year, month + 1, 1)
        } else {
            (year + 1, 1, 1)
        };
        format!("{year:04}{month:02}{day:02}0000")
    }

    /// O último dia inteiro antes da hora. `None` se ela não for o começo de um dia.
    fn before_stamp(text: &str) -> Option<Self> {
        let (date, hour) = text.split_at_checked(8)?;
        if !matches!(hour, "" | "0000" | "000000") {
            return None;
        }
        let Self { year, month, day } = Self::read(date)?;
        match (month, day) {
            (1, 1) => Self::new(year - 1, 12, 31),
            (_, 1) => Self::new(year, month - 1, days_in(year, month - 1)),
            _ => Self::new(year, month, day - 1),
        }
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read(options: &str) -> Option<KeyLimits> {
        KeyLimits::read(Some(options))
    }

    fn with(access: Access) -> KeyLimits {
        KeyLimits {
            access,
            ..KeyLimits::default()
        }
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|&i| i.to_owned()).collect()
    }

    fn command(line: &str, terminal: bool) -> KeyLimits {
        let line = line.to_owned();
        with(Access::Command { line, terminal })
    }

    #[test]
    fn writes_what_was_proved_on_real_servers() {
        let only = |open: &[&str], listen: &[&str]| Tunnels::Only {
            open: list(open),
            listen: list(listen),
        };
        let tunnels = |tunnels| KeyLimits {
            tunnels,
            ..with(Access::Tunnels)
        };
        let cases = [
            (KeyLimits::default(), ""),
            (with(Access::Files), r#"restrict,command="internal-sftp""#),
            (
                with(Access::ReadOnly),
                r#"restrict,command="internal-sftp -R""#,
            ),
            (
                with(Access::Tunnels),
                r#"restrict,port-forwarding,command="exit 1""#,
            ),
            (
                tunnels(only(&["127.0.0.1:7001"], &[])),
                r#"restrict,port-forwarding,command="exit 1",permitopen="127.0.0.1:7001",permitlisten="bloqueado.invalid:1""#,
            ),
            (
                tunnels(only(&[], &["9001"])),
                r#"restrict,port-forwarding,command="exit 1",permitopen="bloqueado.invalid:1",permitlisten="9001""#,
            ),
            (
                command("echo \"oi ana\"", false),
                r#"restrict,command="echo \"oi ana\"""#,
            ),
            (command("tty", true), r#"restrict,pty,command="tty""#),
            (
                KeyLimits {
                    tunnels: Tunnels::Closed,
                    agent: false,
                    x11: false,
                    user_rc: false,
                    from: list(&["10.0.0.5", "192.168.0.0/24"]),
                    until: Some(Day::parse("2027-12-31").unwrap()),
                    verify: true,
                    others: list(&["environment=\"A=b,c\""]),
                    ..KeyLimits::default()
                },
                r#"no-port-forwarding,no-agent-forwarding,no-X11-forwarding,no-user-rc,from="10.0.0.5,192.168.0.0/24",expiry-time="202801010000",verify-required,environment="A=b,c""#,
            ),
        ];
        for (limits, text) in cases {
            assert_eq!(limits.write().as_deref(), Ok(text));
            // Um comando, arquivos e "só túneis" voltam com os túneis que realmente têm.
            let back = read(text).unwrap();
            assert_eq!(back.write().as_deref(), Ok(text));
            assert_eq!(back.access, limits.access);
            assert_eq!(back.is_way_in(), text.is_empty());
        }
        assert_eq!(KeyLimits::read(None), Some(KeyLimits::default()));
    }

    #[test]
    fn reads_options_written_by_others() {
        let open = "restrict,pty,Port-Forwarding,agent-forwarding,X11-forwarding,user-rc";
        assert_eq!(read(open), Some(KeyLimits::default()));
        let guide = read(
            "command=\"bk C:\\\\x \\\"a, b\\\"\",no-port-forwarding,no-X11-forwarding,no-agent-forwarding,no-pty",
        );
        assert_eq!(
            guide.unwrap().access,
            command("bk C:\\\\x \"a, b\"", false).access
        );
        let expired = read("expiry-time=\"20280301\"").unwrap();
        assert_eq!(expired.until.unwrap().to_string(), "2028-02-29");
        let others = read("cert-authority,principals=\"ana,bia\",xpto").unwrap();
        assert_eq!(
            others.others,
            ["cert-authority", "principals=\"ana,bia\"", "xpto"]
        );
        assert!(!others.is_way_in());
    }

    #[test]
    fn does_not_guess() {
        for options in [
            // O comando aceito com túneis abertos não é só um comando.
            "command=\"date\"",
            "restrict,port-forwarding",
            "restrict",
            "no-pty",
            // Um sentido livre e o outro não.
            "permitopen=\"localhost:80\"",
            "restrict,permitopen=\"localhost:80\"",
            "from=\"*.exemplo.com\"",
            "from=\"!10.0.0.5,10.0.0.0/8\"",
            "expiry-time=\"202701011230\"",
            "expiry-time=\"202701010000Z\"",
            // O servidor recusa estas linhas.
            "from=\"10.0.0.5\",from=\"10.0.0.6\"",
            "command=\"date",
            "command=date",
            "no-pty,,no-user-rc",
        ] {
            assert_eq!(read(options), None, "{options}");
        }
    }

    #[test]
    fn checks_what_was_typed() {
        let from = |o: &str| {
            let from = list(&[o]);
            KeyLimits {
                from,
                ..KeyLimits::default()
            }
            .write()
        };
        assert_eq!(from("192.168.0.7/24").unwrap(), "from=\"192.168.0.0/24\"");
        assert_eq!(from(" fd00::7/64").unwrap(), "from=\"fd00::/64\"");
        assert_eq!(from("10.0.0.5/0").unwrap(), "from=\"0.0.0.0/0\"");
        assert_eq!(from("192.168.1.*").unwrap(), "from=\"192.168.1.*\"");
        for wrong in ["", "casa", "10.0.0", "10.0.0.0/33", "10.0.0.5\"", "casa*"] {
            assert_eq!(from(wrong), Err(LimitError::Origin(wrong.into())));
        }
        let through = |open: &[&str], listen: &[&str]| {
            let (open, listen) = (list(open), list(listen));
            KeyLimits {
                tunnels: Tunnels::Only { open, listen },
                ..KeyLimits::default()
            }
            .write()
        };
        assert!(through(&["[::1]:80", "banco:*"], &["8080", "localhost:9"]).is_ok());
        assert_eq!(through(&[], &[]), Err(LimitError::NoTunnel));
        for wrong in ["80", "banco", "banco:0", "banco:99999", "a b:80", "::1:80"] {
            assert!(through(&[wrong], &[]).is_err(), "{wrong}");
        }
        assert!(through(&[], &["porta"]).is_err());
        assert_eq!(command(" ", false).write(), Err(LimitError::NoCommand));
        assert_eq!(command("a\nb", false).write(), Err(LimitError::Command));
        assert_eq!(command("dir C:\\", false).write(), Err(LimitError::Command));
        for wrong in ["2027-02-29", "2027-13-01", "20270101", "2027-1-1", ""] {
            assert_eq!(Day::parse(wrong), Err(LimitError::Day));
        }
        assert_eq!(
            Day::parse("2028-02-28").unwrap().end_stamp(),
            "202802290000"
        );
    }
}
