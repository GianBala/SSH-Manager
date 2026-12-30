//! Arquivos: navegação, transferências e edição no editor do computador.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sshm_application::edits::{EditId, EditStatus, Edits};
use sshm_application::files::{Files, Listing};
use sshm_application::terminal_sessions::SessionId;
use sshm_application::transfers::{
    Direction, OnConflict, Request, TransferId, TransferState, TransferStatus, Transfers,
};
use sshm_domain::files::{Entry, EntryKind};
use tauri::State;

use super::CommandResult;

#[derive(Serialize)]
pub struct EntryDto {
    name: String,
    kind: &'static str,
    link: bool,
    size: u64,
    modified: Option<u64>,
    mode: Option<u32>,
    hidden: bool,
}

impl From<Entry> for EntryDto {
    fn from(entry: Entry) -> Self {
        Self {
            name: entry.name,
            kind: match entry.kind {
                EntryKind::File => "file",
                EntryKind::Folder => "folder",
                EntryKind::Other => "other",
            },
            link: entry.link,
            size: entry.size,
            modified: entry.modified,
            mode: entry.mode,
            hidden: entry.hidden,
        }
    }
}

#[derive(Serialize)]
pub struct ListingDto {
    path: String,
    parent: Option<String>,
    entries: Vec<EntryDto>,
}

impl From<Listing> for ListingDto {
    fn from(listing: Listing) -> Self {
        Self {
            path: listing.path,
            parent: listing.parent,
            entries: listing.entries.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirectionDto {
    Upload,
    Download,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnConflictDto {
    Replace,
    KeepBoth,
    Skip,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequestDto {
    session: SessionId,
    direction: DirectionDto,
    sources: Vec<String>,
    folder: String,
    on_conflict: OnConflictDto,
}

impl From<TransferRequestDto> for Request {
    fn from(request: TransferRequestDto) -> Self {
        Self {
            session: request.session,
            direction: match request.direction {
                DirectionDto::Upload => Direction::Upload,
                DirectionDto::Download => Direction::Download,
            },
            sources: request.sources,
            folder: request.folder,
            on_conflict: match request.on_conflict {
                OnConflictDto::Replace => OnConflict::Replace,
                OnConflictDto::KeepBoth => OnConflict::KeepBoth,
                OnConflictDto::Skip => OnConflict::Skip,
            },
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferDto {
    id: TransferId,
    session: SessionId,
    direction: DirectionDto,
    name: String,
    items: usize,
    folder: String,
    state: &'static str,
    total_bytes: u64,
    done_bytes: u64,
    total_files: usize,
    done_files: usize,
    skipped: usize,
    failed_files: usize,
    error: Option<String>,
}

impl From<TransferStatus> for TransferDto {
    fn from(status: TransferStatus) -> Self {
        Self {
            id: status.id,
            session: status.session,
            direction: match status.direction {
                Direction::Upload => DirectionDto::Upload,
                Direction::Download => DirectionDto::Download,
            },
            name: status.name,
            items: status.items,
            folder: status.folder,
            state: match status.state {
                TransferState::Preparing => "preparing",
                TransferState::Running => "running",
                TransferState::Done => "done",
                TransferState::Cancelled => "cancelled",
                TransferState::Failed => "failed",
            },
            total_bytes: status.total_bytes,
            done_bytes: status.done_bytes,
            total_files: status.total_files,
            done_files: status.done_files,
            skipped: status.skipped,
            failed_files: status.failed_files,
            error: status.error,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct EditDto {
    id: EditId,
    name: String,
    path: String,
    changed: bool,
}

impl From<EditStatus> for EditDto {
    fn from(edit: EditStatus) -> Self {
        Self {
            id: edit.id,
            name: edit.name,
            path: edit.path,
            changed: edit.changed,
        }
    }
}

/// Sem `session`, lista este computador. Sem `path`, começa pela pasta pessoal.
#[tauri::command]
pub async fn file_list(
    files: State<'_, Arc<Files>>,
    session: Option<SessionId>,
    path: Option<String>,
) -> CommandResult<ListingDto> {
    Ok(files.list(session, path.as_deref()).await?.into())
}

#[tauri::command]
pub async fn file_create_folder(
    files: State<'_, Arc<Files>>,
    session: SessionId,
    folder: String,
    name: String,
) -> CommandResult<()> {
    Ok(files.create_folder(session, &folder, &name).await?)
}

#[tauri::command]
pub async fn file_rename(
    files: State<'_, Arc<Files>>,
    session: SessionId,
    path: String,
    name: String,
) -> CommandResult<()> {
    Ok(files.rename(session, &path, &name).await?)
}

#[tauri::command]
pub async fn file_move(
    files: State<'_, Arc<Files>>,
    session: SessionId,
    paths: Vec<String>,
    folder: String,
) -> CommandResult<()> {
    Ok(files.move_to(session, &paths, &folder).await?)
}

#[tauri::command]
pub async fn file_delete(
    files: State<'_, Arc<Files>>,
    session: SessionId,
    paths: Vec<String>,
) -> CommandResult<()> {
    Ok(files.delete(session, &paths).await?)
}

#[tauri::command]
pub async fn file_set_mode(
    files: State<'_, Arc<Files>>,
    session: SessionId,
    paths: Vec<String>,
    mode: u32,
    inside: bool,
) -> CommandResult<()> {
    Ok(files.set_mode(session, &paths, mode, inside).await?)
}

/// Nomes que já existem no destino.
#[tauri::command]
pub async fn transfer_conflicts(
    transfers: State<'_, Arc<Transfers>>,
    request: TransferRequestDto,
) -> CommandResult<Vec<String>> {
    Ok(transfers.conflicts(&request.into()).await?)
}

#[tauri::command]
pub async fn transfer_start(
    transfers: State<'_, Arc<Transfers>>,
    request: TransferRequestDto,
) -> CommandResult<TransferId> {
    Ok(transfers.start(request.into()).await?)
}

#[tauri::command]
pub fn transfer_cancel(transfers: State<'_, Arc<Transfers>>, id: TransferId) {
    transfers.cancel(id);
}

/// `editor` é o programa escolhido nos ajustes; sem ele, vale o do sistema.
#[tauri::command]
pub async fn edit_open(
    edits: State<'_, Arc<Edits>>,
    session: SessionId,
    path: String,
    editor: Option<PathBuf>,
) -> CommandResult<EditDto> {
    Ok(edits.open(session, &path, editor).await?.into())
}

#[tauri::command]
pub async fn edit_send(
    edits: State<'_, Arc<Edits>>,
    id: EditId,
    session: SessionId,
    overwrite: bool,
) -> CommandResult<()> {
    Ok(edits.send(id, session, overwrite).await?)
}

#[tauri::command]
pub async fn edit_close(edits: State<'_, Arc<Edits>>, id: EditId) -> CommandResult<()> {
    edits.close(id).await;
    Ok(())
}
