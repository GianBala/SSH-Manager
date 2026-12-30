// Sem janela de console no Windows na versão final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod paths;
mod screen;

use std::error::Error;
use std::sync::Arc;

use sshm_application::backup::Backup;
use sshm_application::connections::Connections;
use sshm_application::edits::Edits;
use sshm_application::files::Files;
use sshm_application::hosts::Hosts;
use sshm_application::keys::Keys;
use sshm_application::ports::{
    HostRepository, KeyStore, SecretVault, ServerKeyStore, SettingsStore, SnippetRepository,
    SshConfigSource, TunnelRepository, UserInterface,
};
use sshm_application::secrets::Secrets;
use sshm_application::snippets::Snippets;
use sshm_application::terminal_sessions::TerminalSessions;
use sshm_application::transfers::Transfers;
use sshm_application::tunnels::Tunnels;
use sshm_infrastructure::backup_file::SealedBackup;
use sshm_infrastructure::database::Database;
use sshm_infrastructure::files::private_dir;
use sshm_infrastructure::known_hosts::KnownHostsFile;
use sshm_infrastructure::local_files::LocalFiles;
use sshm_infrastructure::local_ports::LoopbackPorts;
use sshm_infrastructure::local_shell::PtyShell;
use sshm_infrastructure::ssh::RusshConnector;
use sshm_infrastructure::ssh_directory::SshDirectory;
use sshm_infrastructure::text_editor::SystemEditor;
use sshm_infrastructure::vault::Vault;
use tauri::{App, Manager};

use crate::commands::desktop::Transcripts;
use crate::paths::Paths;
use crate::screen::Screen;

/// Único lugar que conhece as implementações concretas e as liga aos casos de uso.
fn setup(app: &mut App) -> Result<(), Box<dyn Error>> {
    let paths = Paths::resolve(app.handle())?;
    let screen = Arc::new(Screen::default());
    let ui: Arc<dyn UserInterface> = screen.clone();
    let store = Arc::new(Database::open(&paths.data.join("dados.db"))?);
    let database: Arc<dyn HostRepository> = store.clone();
    let snippets: Arc<dyn SnippetRepository> = store.clone();
    let tunnels: Arc<dyn TunnelRepository> = store.clone();
    let settings: Arc<dyn SettingsStore> = store;
    let folder = Arc::new(SshDirectory::new(paths.ssh.clone(), paths.home.clone()));
    let keys: Arc<dyn KeyStore> = folder.clone();
    let config: Arc<dyn SshConfigSource> = folder;
    let server_keys: Arc<dyn ServerKeyStore> =
        Arc::new(KnownHostsFile::new(paths.ssh.join("known_hosts")));
    let vault: Arc<dyn SecretVault> =
        Arc::new(Vault::new(paths.vault_service, paths.data.join("cofre")));

    let secrets = Secrets::new(vault, ui.clone());
    let connections = Arc::new(Connections::new(
        Arc::new(RusshConnector),
        server_keys,
        database.clone(),
        keys.clone(),
        secrets.clone(),
        ui.clone(),
    ));
    app.manage(Backup {
        hosts: database.clone(),
        keys: keys.clone(),
        snippets: snippets.clone(),
        tunnels: tunnels.clone(),
        file: Arc::new(SealedBackup),
    });
    app.manage(Snippets::new(snippets));
    app.manage(Tunnels::new(
        connections.clone(),
        tunnels,
        Arc::new(LoopbackPorts),
        ui.clone(),
    ));
    app.manage(Hosts::new(
        database.clone(),
        keys.clone(),
        config,
        secrets.clone(),
    ));
    app.manage(Keys::new(
        keys,
        database.clone(),
        connections.clone(),
        secrets,
    ));
    let sessions = Arc::new(TerminalSessions::new(
        connections.clone(),
        Arc::new(PtyShell::new(paths.home.clone())),
        database,
        ui.clone(),
    ));
    let files = Arc::new(Files::new(
        sessions.clone(),
        Arc::new(LocalFiles::new(paths.home)),
    ));
    private_dir(&paths.edits)?;
    app.manage(Arc::new(Transfers::new(files.clone(), ui.clone())));
    app.manage(Arc::new(Edits::new(
        sessions.clone(),
        files.clone(),
        Arc::new(SystemEditor),
        ui,
        &paths.edits,
    )));
    app.manage(files);
    app.manage(sessions);
    app.manage(settings);
    app.manage(Transcripts::new(paths.transcripts));
    app.manage(connections);
    app.manage(screen);
    Ok(())
}

fn main() {
    use commands::{backup, desktop, files, hosts, keys, screen, snippets, terminal, tunnels};
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            screen::screen_attach,
            screen::question_answer,
            hosts::host_list,
            hosts::host_create,
            hosts::host_update,
            hosts::host_remove,
            hosts::host_restore,
            hosts::host_has_password,
            hosts::host_set_password,
            hosts::import_preview,
            hosts::import_hosts,
            keys::key_list,
            keys::key_generate,
            keys::key_import,
            keys::key_rename,
            keys::key_delete,
            keys::key_install,
            desktop::settings_load,
            desktop::settings_save,
            desktop::link_open,
            desktop::transcript_save,
            desktop::transcript_folder_open,
            files::file_list,
            files::file_create_folder,
            files::file_rename,
            files::file_move,
            files::file_delete,
            files::file_set_mode,
            files::transfer_conflicts,
            files::transfer_start,
            files::transfer_cancel,
            files::edit_open,
            files::edit_send,
            files::edit_close,
            snippets::snippet_list,
            snippets::snippet_create,
            snippets::snippet_update,
            snippets::snippet_remove,
            snippets::snippet_restore,
            tunnels::tunnel_list,
            tunnels::tunnel_create,
            tunnels::tunnel_update,
            tunnels::tunnel_remove,
            tunnels::tunnel_restore,
            tunnels::tunnel_start,
            tunnels::tunnel_stop,
            backup::backup_export,
            backup::backup_restore,
            terminal::terminal_open,
            terminal::terminal_open_local,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_ack,
            terminal::terminal_close,
            terminal::server_trust,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("não foi possível iniciar o SSH Manager: {error}");
        std::process::exit(1);
    }
}
