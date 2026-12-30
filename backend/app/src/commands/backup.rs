use std::path::PathBuf;

use serde::Serialize;
use sshm_application::backup::{Backup, Count};
use sshm_domain::secret::Secret;
use tauri::State;

use super::CommandResult;

#[derive(Serialize)]
pub struct CountDto {
    hosts: usize,
    keys: usize,
    snippets: usize,
    tunnels: usize,
}

impl From<Count> for CountDto {
    fn from(count: Count) -> Self {
        Self {
            hosts: count.hosts,
            keys: count.keys,
            snippets: count.snippets,
            tunnels: count.tunnels,
        }
    }
}

#[tauri::command(async)]
pub fn backup_export(
    backup: State<'_, Backup>,
    path: PathBuf,
    password: String,
) -> CommandResult<CountDto> {
    Ok(backup.export(&path, &Secret::new(password))?.into())
}

/// Devolve o que foi acrescentado; o que já existia não muda.
#[tauri::command(async)]
pub fn backup_restore(
    backup: State<'_, Backup>,
    path: PathBuf,
    password: String,
) -> CommandResult<CountDto> {
    Ok(backup.restore(&path, &Secret::new(password))?.into())
}
