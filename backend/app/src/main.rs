// Sem janela de console no Windows na versão final.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod paths;
mod screen;
mod startup;

use std::error::Error;
use std::sync::Arc;

use sshm_application::backup::Backup;
use sshm_application::connections::Connections;
use sshm_application::edits::Edits;
use sshm_application::external::External;
use sshm_application::files::Files;
use sshm_application::hosts::Hosts;
use sshm_application::keys::Keys;
use sshm_application::ports::{
    HostRepository, KeyStore, Programs, SecretVault, ServerKeyStore, SettingsStore,
    SnippetRepository, SshConfigSource, TunnelRepository, UserInterface,
};
use sshm_application::searches::Searches;
use sshm_application::secrets::Secrets;
use sshm_application::snippets::Snippets;
use sshm_application::terminal_sessions::TerminalSessions;
use sshm_application::this_computer::ThisComputer;
use sshm_application::transfers::Transfers;
use sshm_application::tunnels::Tunnels;
use sshm_infrastructure::backup_file::SealedBackup;
use sshm_infrastructure::database::Database;
use sshm_infrastructure::diagnostics;
use sshm_infrastructure::external_connections::SystemConnections;
use sshm_infrastructure::files::{InUse, private_dir};
use sshm_infrastructure::known_hosts::KnownHostsFile;
use sshm_infrastructure::local_files::LocalFiles;
use sshm_infrastructure::local_ports::LoopbackPorts;
use sshm_infrastructure::local_shell::PtyShell;
use sshm_infrastructure::programs::InstalledPrograms;
use sshm_infrastructure::ssh::RusshConnector;
use sshm_infrastructure::ssh_directory::SshDirectory;
use sshm_infrastructure::this_computer::SystemServer;
use sshm_infrastructure::this_computer::elevation::{self, Elevation};
use sshm_infrastructure::vault::Vault;
use tauri::{Builder, Manager, RunEvent, Wry};

use crate::commands::desktop::{LogFolder, Transcripts};
use crate::paths::Paths;
use crate::screen::Screen;

/// Vale até o aplicativo terminar.
struct InUseGuard(#[allow(dead_code)] Option<InUse>);

/// Único lugar que conhece as implementações concretas e as liga aos casos de uso.
fn compose(app: Builder<Wry>, paths: Paths) -> Result<Builder<Wry>, Box<dyn Error>> {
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
        Arc::new(RusshConnector::default()),
        server_keys,
        database.clone(),
        keys.clone(),
        secrets.clone(),
        ui.clone(),
    ));
    let app = app.manage(Backup {
        hosts: database.clone(),
        keys: keys.clone(),
        snippets: snippets.clone(),
        tunnels: tunnels.clone(),
        file: Arc::new(SealedBackup),
    });
    let app = app.manage(Snippets::new(snippets));
    let app = app.manage(Tunnels::new(
        connections.clone(),
        tunnels,
        Arc::new(LoopbackPorts),
        ui.clone(),
    ));
    let app = app.manage(Arc::new(External::new(
        Arc::new(SystemConnections),
        database.clone(),
    )));
    let app = app.manage(ThisComputer::new(
        Arc::new(SystemServer::new(paths.ssh.clone())),
        Arc::new(Elevation::default()),
    ));
    let app = app.manage(Hosts::new(
        database.clone(),
        keys.clone(),
        config.clone(),
        secrets.clone(),
    ));
    let app = app.manage(Keys::new(
        keys,
        config,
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
    let programs: Arc<dyn Programs> = Arc::new(InstalledPrograms);
    let app = app.manage(Arc::new(Searches::new(files.clone())));
    let app = app.manage(Arc::new(Transfers::new(files.clone(), ui.clone())));
    private_dir(&paths.edits)?;
    let edits = Arc::new(Edits::new(
        sessions.clone(),
        files.clone(),
        programs.clone(),
        ui,
        &paths.edits,
    ));
    // Outra cópia do aplicativo pode estar com os arquivos dela abertos nesta pasta.
    let alone = || tauri::async_runtime::block_on(edits.sweep());
    let in_use = InUse::claim(&paths.data.join("em-uso"), alone)
        .inspect_err(|e| log::warn!("cópias de uma execução anterior: {e}"));
    let app = app.manage(InUseGuard(in_use.ok())).manage(edits);
    let app = app.manage(programs);
    let app = app.manage(files);
    let app = app.manage(sessions);
    let app = app.manage(settings);
    let app = app.manage(LogFolder(paths.logs));
    let app = app.manage(Transcripts::new(paths.transcripts));
    let app = app.manage(connections);
    let app = app.manage(screen);
    Ok(app)
}

fn main() {
    use commands::{
        backup, desktop, external, files, hosts, keys, screen, snippets, terminal, this_computer,
        tunnels,
    };
    // Aberto por outra cópia do aplicativo, só para uma tarefa de administrador.
    if elevation::serves() {
        return;
    }
    if startup::shows_failure() {
        return;
    }
    startup::watch();
    let context = tauri::generate_context!();
    let paths = Paths::resolve(&context.config().identifier).unwrap_or_else(|e| startup::fail(&e));
    match diagnostics::start(&paths.logs) {
        Ok(()) => startup::logging_to(paths.logs.clone()),
        Err(error) => eprintln!("sem registro de diagnóstico: {error}"),
    }
    log::info!(
        "SSH Manager {} iniciado em {} {}, com o navegador embutido {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        tauri::webview_version().unwrap_or_else(|_| "ausente".into()),
    );
    let app = compose(Builder::default(), paths).unwrap_or_else(|e| startup::fail(&e.to_string()));
    let result = app
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|_| {
            startup::ready();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            screen::screen_attach,
            screen::question_answer,
            hosts::host_list,
            hosts::host_create,
            hosts::host_update,
            hosts::host_set_favorite,
            hosts::host_remove,
            hosts::host_restore,
            hosts::host_has_password,
            hosts::host_set_password,
            hosts::host_password_elsewhere,
            hosts::host_keep_password,
            hosts::import_preview,
            hosts::import_hosts,
            keys::key_list,
            keys::key_generate,
            keys::key_import,
            keys::key_rename,
            keys::key_delete,
            keys::key_install,
            keys::key_cited_by,
            desktop::system_language,
            desktop::settings_load,
            desktop::settings_save,
            desktop::link_open,
            desktop::transcript_save,
            desktop::transcript_folder_open,
            desktop::log_folder_open,
            desktop::log_screen_error,
            external::external_list,
            external::external_end,
            this_computer::computer_overview,
            this_computer::computer_inspect,
            this_computer::computer_incoming,
            this_computer::computer_end,
            this_computer::computer_turn_on,
            this_computer::computer_turn_off,
            this_computer::computer_allow_public,
            this_computer::computer_set_passwords,
            this_computer::computer_read_public,
            this_computer::computer_authorize,
            this_computer::computer_revoke,
            this_computer::computer_set_limits,
            this_computer::computer_set_active,
            files::files_open,
            files::file_list,
            files::file_start,
            files::file_create_folder,
            files::file_rename,
            files::file_move,
            files::file_delete,
            files::file_set_mode,
            files::transfer_conflicts,
            files::transfer_start,
            files::transfer_retry,
            files::transfer_cancel,
            files::search_start,
            files::search_cancel,
            files::file_groups,
            files::program_list,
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
            tunnels::tunnel_acknowledge,
            tunnels::tunnel_start,
            tunnels::tunnel_stop,
            backup::backup_export,
            backup::backup_restore,
            terminal::terminal_open,
            terminal::terminal_reopen,
            terminal::terminal_open_local,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_ack,
            terminal::terminal_close,
            terminal::server_trust,
        ])
        .build(context);
    match result {
        Ok(app) => app.run(|app, event| {
            if let RunEvent::Exit = event {
                // As cópias dos arquivos abertos não podem sobrar no disco, a não ser as não enviadas.
                tauri::async_runtime::block_on(app.state::<Arc<Edits>>().close_all());
                log::info!("SSH Manager encerrado");
            }
        }),
        Err(error) => startup::fail(&error.to_string()),
    }
}
