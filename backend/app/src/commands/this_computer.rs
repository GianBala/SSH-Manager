//! Este computador como servidor SSH.

use std::path::PathBuf;

use serde::Serialize;
use sshm_application::ports::{AuthorizedKey, Firewall, Incoming, ProcessId, ServerError};
use sshm_application::this_computer::{AuthorizeError, Overview, ThisComputer};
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
    firewall: &'static str,
    /// `null` se só um administrador pode ver.
    passwords: Option<bool>,
    keys_protected: bool,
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
pub struct AuthorizedKeyDto {
    kind: String,
    fingerprint: String,
    comment: String,
    limited: bool,
    line: String,
}

impl From<AuthorizedKey> for AuthorizedKeyDto {
    fn from(key: AuthorizedKey) -> Self {
        Self {
            kind: key.kind,
            fingerprint: key.fingerprint,
            comment: key.comment,
            limited: key.limited,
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
            firewall: match status.firewall {
                Firewall::Open => "open",
                Firewall::Partial => "partial",
                Firewall::Closed => "closed",
                Firewall::Off => "off",
                Firewall::Unknown => "unknown",
            },
            passwords: status.passwords,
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
}

impl From<Incoming> for IncomingDto {
    fn from(incoming: Incoming) -> Self {
        Self {
            pid: incoming.id.pid,
            started: incoming.id.started,
            address: incoming.address,
            user: incoming.user,
        }
    }
}

impl From<ServerError> for CommandError {
    fn from(error: ServerError) -> Self {
        match error {
            ServerError::Cancelled => Self::Cancelled,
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

#[tauri::command(async)]
pub fn computer_end(computer: Computer<'_>, pid: u32, started: u64) -> CommandResult<()> {
    Ok(computer.end(ProcessId { pid, started })?)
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
