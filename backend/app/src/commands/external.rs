//! Conexões SSH abertas fora do aplicativo.

use std::sync::Arc;

use serde::Serialize;
use sshm_application::external::{External, ExternalConnection};
use sshm_application::ports::{OpenedBy, ProcessId};
use sshm_domain::external::SshDestination;
use tauri::State;

use super::{CommandResult, failed};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalDto {
    pid: u32,
    /// Em segundos desde 1970.
    started: u64,
    program: String,
    windowed: bool,
    /// `null` se foi o usuário, em um terminal do sistema.
    opened_by: Option<OpenedByDto>,
    host: Option<String>,
    destinations: Vec<String>,
    mine: bool,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OpenedByDto {
    ThisApp,
    Program { name: String },
}

impl From<ExternalConnection> for ExternalDto {
    fn from(ExternalConnection { process, host }: ExternalConnection) -> Self {
        let destinations = match process.destination {
            Some(destination) => vec![destination.to_string()],
            None => {
                let remotes = process.remotes.iter().map(|remote| {
                    let destination = SshDestination {
                        user: None,
                        address: remote.ip().to_string(),
                        port: Some(remote.port()),
                    };
                    destination.to_string()
                });
                remotes.collect()
            }
        };
        Self {
            pid: process.id.pid,
            started: process.id.started,
            program: process.program,
            windowed: process.windowed,
            opened_by: match process.opened_by {
                OpenedBy::User => None,
                OpenedBy::ThisApp => Some(OpenedByDto::ThisApp),
                OpenedBy::Program(name) => Some(OpenedByDto::Program { name }),
            },
            host,
            destinations,
            mine: process.mine,
        }
    }
}

#[tauri::command(async)]
pub fn external_list(external: State<'_, Arc<External>>) -> CommandResult<Vec<ExternalDto>> {
    let found = external.list().map_err(failed)?;
    Ok(found.into_iter().map(Into::into).collect())
}

#[tauri::command(async)]
pub fn external_end(
    external: State<'_, Arc<External>>,
    pid: u32,
    started: u64,
) -> CommandResult<()> {
    external.end(ProcessId { pid, started }).map_err(failed)
}
