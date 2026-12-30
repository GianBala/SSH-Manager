use std::path::PathBuf;

use tauri::{AppHandle, Manager};

/// Pasta das chaves e do `known_hosts`, a mesma do comando `ssh`.
/// `SSH_MANAGER_SSH_DIR` aponta para outra pasta, para os testes não tocarem na real.
pub fn ssh_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    match std::env::var_os("SSH_MANAGER_SSH_DIR") {
        Some(dir) if !dir.is_empty() => Ok(dir.into()),
        _ => Ok(app.path().home_dir()?.join(".ssh")),
    }
}
