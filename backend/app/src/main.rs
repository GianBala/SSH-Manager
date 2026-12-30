// Sem janela de console no Windows na versão final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod paths;

use std::sync::Arc;

use sshm_application::terminal_sessions::TerminalSessions;
use sshm_infrastructure::known_hosts::KnownHostsFile;
use sshm_infrastructure::ssh::RusshConnector;

fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            use tauri::Manager;
            let ssh_dir = paths::ssh_dir(app.handle())?;
            app.manage(TerminalSessions::new(
                Arc::new(RusshConnector),
                Arc::new(KnownHostsFile::new(ssh_dir.join("known_hosts"))),
            ));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::terminal_open,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_ack,
            commands::terminal_close,
            commands::server_trust,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("não foi possível iniciar o SSH Manager: {error}");
        std::process::exit(1);
    }
}
