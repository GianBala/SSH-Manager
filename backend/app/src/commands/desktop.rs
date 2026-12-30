//! Preferências e integração com o sistema: navegador e pasta de saídas guardadas.

use std::path::PathBuf;
use std::sync::Arc;

use sshm_application::ports::{SettingsStore, TranscriptStore};
use sshm_domain::text::{is_web_link, safe_file_name};
use sshm_infrastructure::transcripts::TranscriptFolder;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::{CommandResult, failed};

/// Preferências são poucas e pequenas; mais que isto só pode ser engano.
const MAX_SETTINGS: usize = 64 * 1024;

pub struct Transcripts {
    dir: PathBuf,
    store: TranscriptFolder,
}

impl Transcripts {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            store: TranscriptFolder::new(dir.clone()),
            dir,
        }
    }
}

/// Onde fica o registro de diagnóstico.
pub struct LogFolder(pub PathBuf);

/// O mesmo que a janela de falha ao iniciar usa. O da tela pode ser outro, quando falta ao Linux o
/// pacote do idioma.
#[tauri::command(async)]
pub fn system_language() -> Option<String> {
    sys_locale::get_locale()
}

#[tauri::command(async)]
pub fn settings_load(settings: State<'_, Arc<dyn SettingsStore>>) -> CommandResult<Option<String>> {
    Ok(settings.load()?)
}

#[tauri::command(async)]
pub fn settings_save(
    settings: State<'_, Arc<dyn SettingsStore>>,
    value: String,
) -> CommandResult<()> {
    if value.len() > MAX_SETTINGS {
        return Err(failed("preferências grandes demais"));
    }
    Ok(settings.save(&value)?)
}

/// Abre no navegador um endereço que apareceu no terminal.
#[tauri::command(async)]
pub fn link_open(app: AppHandle, url: String) -> CommandResult<()> {
    if !is_web_link(&url) {
        return Err(failed("só páginas da web podem ser abertas"));
    }
    app.opener().open_url(url, None::<&str>).map_err(failed)
}

/// Guarda a saída de um terminal e devolve onde ela ficou.
#[tauri::command(async)]
pub fn transcript_save(
    transcripts: State<'_, Transcripts>,
    name: String,
    text: String,
) -> CommandResult<PathBuf> {
    Ok(transcripts.store.save(&safe_file_name(&name), &text)?)
}

#[tauri::command(async)]
pub fn transcript_folder_open(
    app: AppHandle,
    transcripts: State<'_, Transcripts>,
) -> CommandResult<()> {
    let dir = transcripts.dir.to_string_lossy();
    app.opener().open_path(dir, None::<&str>).map_err(failed)
}

#[tauri::command(async)]
pub fn log_folder_open(app: AppHandle, folder: State<'_, LogFolder>) -> CommandResult<()> {
    let dir = folder.0.to_string_lossy();
    app.opener().open_path(dir, None::<&str>).map_err(failed)
}

/// Um erro inesperado na própria tela, que não passou por nenhum comando.
#[tauri::command]
pub fn log_screen_error(message: String) {
    log::error!("tela: {message}");
}
