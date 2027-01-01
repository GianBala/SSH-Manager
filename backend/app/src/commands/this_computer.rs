//! Este computador como servidor SSH.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sshm_application::ports::{
    Activity, AuthorizedKey, Firewall, Incoming, ProcessId, ServerError, SignIn,
};
use sshm_application::this_computer::{AuthorizeError, LimitsError, Overview, ThisComputer};
use sshm_domain::authorized_keys::Entry;
use sshm_domain::key_limits::{Access, Day, KeyLimits, LimitError, Tunnels};
use tauri::State;

use super::{CommandError, CommandResult, failed};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewDto {
    windows: bool,
    manageable: bool,
    installed: bool,
    running: bool,
    automatic: bool,
    ports: Vec<u16>,
    /// As portas são as de costume; só um administrador pode ver as verdadeiras.
    ports_guessed: bool,
    firewall: &'static str,
    /// `null` se só um administrador pode ver.
    passwords: Option<bool>,
    /// `null` se só um administrador pode ver.
    password_exceptions: Option<bool>,
    keys_protected: bool,
    other_keys: Vec<String>,
    on_blocked_public: bool,
    entrances: Vec<EntranceDto>,
    /// `null` se não puderam ser lidas; o motivo, se houver, está em `keys_error`.
    keys: Option<Vec<AuthorizedKeyDto>>,
    keys_error: Option<String>,
}

#[derive(Serialize)]
pub struct EntranceDto {
    network: String,
    ip: String,
    command: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizedKeyDto {
    kind: String,
    fingerprint: String,
    comment: String,
    active: bool,
    /// `null` se foram escritos de um jeito que o aplicativo não edita.
    limits: Option<LimitsDto>,
    options: String,
    hardware: bool,
    line: String,
    /// Só a chave, sem os limites.
    public_line: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitsDto {
    access: AccessDto,
    /// Só no acesso `command`.
    command: String,
    terminal: bool,
    tunnels: TunnelsDto,
    open: Vec<String>,
    listen: Vec<String>,
    from: Vec<String>,
    /// Como `2027-01-31`.
    until: Option<String>,
    agent: bool,
    x11: bool,
    user_rc: bool,
    verify: bool,
    /// O que a tela só mostra. Na volta, vale o que está no arquivo.
    others: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum AccessDto {
    Full,
    Files,
    ReadOnly,
    Tunnels,
    Command,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum TunnelsDto {
    All,
    None,
    Only,
}

impl From<KeyLimits> for LimitsDto {
    fn from(limits: KeyLimits) -> Self {
        let (access, command, terminal) = match limits.access {
            Access::Full => (AccessDto::Full, String::new(), false),
            Access::Files => (AccessDto::Files, String::new(), false),
            Access::ReadOnly => (AccessDto::ReadOnly, String::new(), false),
            Access::Tunnels => (AccessDto::Tunnels, String::new(), false),
            Access::Command { line, terminal } => (AccessDto::Command, line, terminal),
        };
        let (tunnels, open, listen) = match limits.tunnels {
            Tunnels::All => (TunnelsDto::All, vec![], vec![]),
            Tunnels::Closed => (TunnelsDto::None, vec![], vec![]),
            Tunnels::Only { open, listen } => (TunnelsDto::Only, open, listen),
        };
        Self {
            access,
            command,
            terminal,
            tunnels,
            open,
            listen,
            from: limits.from,
            until: limits.until.map(|day| day.to_string()),
            agent: limits.agent,
            x11: limits.x11,
            user_rc: limits.user_rc,
            verify: limits.verify,
            others: limits.others,
        }
    }
}

impl TryFrom<LimitsDto> for KeyLimits {
    type Error = LimitError;

    fn try_from(dto: LimitsDto) -> Result<Self, LimitError> {
        Ok(Self {
            access: match dto.access {
                AccessDto::Full => Access::Full,
                AccessDto::Files => Access::Files,
                AccessDto::ReadOnly => Access::ReadOnly,
                AccessDto::Tunnels => Access::Tunnels,
                AccessDto::Command => Access::Command {
                    line: dto.command,
                    terminal: dto.terminal,
                },
            },
            tunnels: match dto.tunnels {
                TunnelsDto::All => Tunnels::All,
                TunnelsDto::None => Tunnels::Closed,
                TunnelsDto::Only => Tunnels::Only {
                    open: dto.open,
                    listen: dto.listen,
                },
            },
            from: dto.from,
            until: dto.until.as_deref().map(Day::parse).transpose()?,
            agent: dto.agent,
            x11: dto.x11,
            user_rc: dto.user_rc,
            verify: dto.verify,
            others: dto.others,
        })
    }
}

impl From<AuthorizedKey> for AuthorizedKeyDto {
    fn from(key: AuthorizedKey) -> Self {
        let public = Entry::read(&key.line).map(|entry| entry.key);
        let public = public.map(|k| format!("{} {} {}", k.algorithm, k.material, k.comment));
        Self {
            public_line: public.unwrap_or_default().trim_end().to_owned(),
            kind: key.kind,
            fingerprint: key.fingerprint,
            comment: key.comment,
            active: key.active,
            limits: key.limits.map(Into::into),
            options: key.options,
            hardware: key.hardware,
            line: key.line,
        }
    }
}

impl From<Overview> for OverviewDto {
    fn from(overview: Overview) -> Self {
        let status = overview.status;
        let (keys, keys_error) = match overview.keys {
            Some(Ok(keys)) => (Some(keys.into_iter().map(Into::into).collect()), None),
            Some(Err(error)) => (None, Some(error.to_string())),
            None => (None, None),
        };
        let entrances = overview.entrances.into_iter().map(|e| EntranceDto {
            network: e.address.network,
            ip: e.address.ip.to_string(),
            command: e.command,
        });
        Self {
            windows: cfg!(windows),
            manageable: status.manageable,
            installed: status.installed,
            running: status.running,
            automatic: status.automatic,
            ports: status.ports,
            ports_guessed: status.ports_guessed,
            firewall: match status.firewall {
                Firewall::Open => "open",
                Firewall::Partial => "partial",
                Firewall::Private => "private",
                Firewall::Closed => "closed",
                Firewall::Off => "off",
                Firewall::Unknown => "unknown",
            },
            passwords: status.passwords,
            password_exceptions: status.password_exceptions,
            other_keys: status.other_keys,
            on_blocked_public: status.on_blocked_public,
            keys_protected: status.keys_protected,
            entrances: entrances.collect(),
            keys,
            keys_error,
        }
    }
}

#[derive(Serialize)]
pub struct IncomingDto {
    pid: u32,
    /// Em segundos desde 1970, ou 0 se o sistema não informar.
    started: u64,
    address: String,
    user: Option<String>,
    /// Entrou com senha.
    password: bool,
    /// Da chave com que entrou. `null` também se o sistema não informar.
    fingerprint: Option<String>,
    /// O que a pessoa abriu. `null` se o sistema não informar.
    activity: Option<ActivityDto>,
}

#[derive(Serialize)]
pub struct ActivityDto {
    terminal: bool,
    command: bool,
    files: bool,
    /// Aberto pelo aplicativo no outro computador.
    tunnel: bool,
}

impl From<Activity> for ActivityDto {
    fn from(activity: Activity) -> Self {
        Self {
            terminal: activity.terminal,
            command: activity.command,
            files: activity.files,
            tunnel: activity.tunnel,
        }
    }
}

impl From<Incoming> for IncomingDto {
    fn from(incoming: Incoming) -> Self {
        Self {
            pid: incoming.id.pid,
            started: incoming.id.started,
            address: incoming.address,
            user: incoming.user,
            password: incoming.sign_in == Some(SignIn::Password),
            fingerprint: match incoming.sign_in {
                Some(SignIn::Key(fingerprint)) => Some(fingerprint),
                _ => None,
            },
            activity: incoming.activity.map(Into::into),
        }
    }
}

impl From<ServerError> for CommandError {
    fn from(error: ServerError) -> Self {
        match error {
            ServerError::Cancelled => Self::Cancelled,
            ServerError::KeyInactive => Self::KeyInactive,
            ServerError::NoPrompt { command } => Self::NeedsTerminal { command },
            other => failed(other),
        }
    }
}

impl From<AuthorizeError> for CommandError {
    fn from(error: AuthorizeError) -> Self {
        match error {
            AuthorizeError::Server(error) => error.into(),
            AuthorizeError::Line(error) => failed(error),
        }
    }
}

impl From<LimitsError> for CommandError {
    fn from(error: LimitsError) -> Self {
        match error {
            LimitsError::Server(error) => error.into(),
            LimitsError::Limit(error) => failed(error),
        }
    }
}

type Computer<'a> = State<'a, ThisComputer>;

#[tauri::command(async)]
pub fn computer_overview(computer: Computer<'_>) -> CommandResult<OverviewDto> {
    Ok(computer.overview()?.into())
}

/// Pede a permissão para mostrar o que o sistema esconde.
#[tauri::command(async)]
pub fn computer_inspect(computer: Computer<'_>) -> CommandResult<()> {
    Ok(computer.inspect()?)
}

#[tauri::command(async)]
pub fn computer_incoming(computer: Computer<'_>) -> CommandResult<Vec<IncomingDto>> {
    Ok(computer.incoming()?.into_iter().map(Into::into).collect())
}

/// Uma conexão, pelo processo que a atende.
#[derive(Deserialize)]
pub struct ProcessDto {
    pid: u32,
    started: u64,
}

#[tauri::command(async)]
pub fn computer_end(computer: Computer<'_>, connections: Vec<ProcessDto>) -> CommandResult<()> {
    let ids: Vec<_> = connections
        .into_iter()
        .map(|c| ProcessId {
            pid: c.pid,
            started: c.started,
        })
        .collect();
    Ok(computer.end(&ids)?)
}

#[tauri::command(async)]
pub fn computer_turn_on(computer: Computer<'_>) -> CommandResult<()> {
    Ok(computer.turn_on()?)
}

#[tauri::command(async)]
pub fn computer_turn_off(computer: Computer<'_>) -> CommandResult<()> {
    Ok(computer.turn_off()?)
}

#[tauri::command(async)]
pub fn computer_allow_public(computer: Computer<'_>, allowed: bool) -> CommandResult<()> {
    Ok(computer.allow_public(allowed)?)
}

#[tauri::command(async)]
pub fn computer_set_passwords(computer: Computer<'_>, allowed: bool) -> CommandResult<()> {
    Ok(computer.set_passwords(allowed)?)
}

#[tauri::command(async)]
pub fn computer_read_public(computer: Computer<'_>, path: PathBuf) -> CommandResult<String> {
    Ok(computer.read_public(&path)?)
}

#[tauri::command(async)]
pub fn computer_authorize(computer: Computer<'_>, text: String) -> CommandResult<()> {
    Ok(computer.authorize(&text)?)
}

#[tauri::command(async)]
pub fn computer_revoke(computer: Computer<'_>, line: String) -> CommandResult<()> {
    Ok(computer.revoke(&line)?)
}

#[tauri::command(async)]
pub fn computer_set_limits(
    computer: Computer<'_>,
    line: String,
    limits: LimitsDto,
) -> CommandResult<()> {
    let limits = limits.try_into().map_err(LimitsError::Limit)?;
    Ok(computer.set_limits(&line, limits)?)
}

#[tauri::command(async)]
pub fn computer_set_active(
    computer: Computer<'_>,
    line: String,
    active: bool,
) -> CommandResult<()> {
    Ok(computer.set_active(&line, active)?)
}
