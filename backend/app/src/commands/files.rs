//! Arquivos: navegação, transferências e edição no editor do computador.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sshm_application::edits::{EditId, EditStatus, Edits};
use sshm_application::files::{Files, Listing};
use sshm_application::ports::{Program, Programs, SearchSink};
use sshm_application::searches::{Found, SearchEnd, SearchId, SearchRequest, Searches, Seen};
use sshm_application::terminal_sessions::SessionId;
use sshm_application::transfers::{
    Direction, OnConflict, Request, TransferId, TransferState, TransferStatus, Transfers,
};
use sshm_domain::file_group::FileGroup;
use sshm_domain::files::{Entry, EntryKind};
use sshm_domain::name_query::NameQuery;
use tauri::State;
use tauri::ipc::Channel;

use super::{CommandResult, failed};

#[derive(Clone, Serialize)]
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

#[derive(Serialize)]
pub struct StartDto {
    listing: ListingDto,
    /// A pasta pedida não abriu, e esta é a pessoal.
    fallback: bool,
}

/// A primeira pasta de um servidor. Se `folder` não abrir, é a pessoal.
#[tauri::command]
pub async fn file_start(
    files: State<'_, Arc<Files>>,
    session: SessionId,
    folder: String,
) -> CommandResult<StartDto> {
    let (listing, fallback) = files.start(session, &folder).await?;
    Ok(StartDto {
        listing: listing.into(),
        fallback,
    })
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
pub async fn transfer_retry(
    transfers: State<'_, Arc<Transfers>>,
    id: TransferId,
    session: SessionId,
) -> CommandResult<TransferId> {
    Ok(transfers.retry(id, session).await?)
}

#[tauri::command]
pub fn transfer_cancel(transfers: State<'_, Arc<Transfers>>, id: TransferId) {
    transfers.cancel(id);
}

#[derive(Clone, Serialize)]
pub struct FoundDto {
    folder: String,
    entry: EntryDto,
}

/// Andamento de uma busca. `ended` é sempre a última mensagem.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SearchEvent {
    Found {
        found: Vec<FoundDto>,
        folders: usize,
        unread: usize,
    },
    Ended {
        end: &'static str,
        error: Option<String>,
    },
}

struct SearchChannel(Channel<SearchEvent>);

impl SearchSink for SearchChannel {
    fn found(&self, found: Vec<Found>, seen: Seen) {
        let found = found.into_iter().map(|f| FoundDto {
            folder: f.folder,
            entry: f.entry.into(),
        });
        // Falha aqui significa que a janela fechou, o que também encerra a busca.
        let _ = self.0.send(SearchEvent::Found {
            found: found.collect(),
            folders: seen.folders,
            unread: seen.unread,
        });
    }

    fn ended(&self, end: SearchEnd) {
        let error = match &end {
            SearchEnd::Failed(error) => Some(error.to_string()),
            _ => None,
        };
        let end = match end {
            SearchEnd::Complete => "complete",
            SearchEnd::Limited => "limited",
            SearchEnd::Cancelled => "cancelled",
            SearchEnd::Failed(_) => "failed",
        };
        let _ = self.0.send(SearchEvent::Ended { end, error });
    }
}

/// Busca pelo nome em `folder` e nas pastas dentro dela. Sem `session`, neste computador.
#[tauri::command]
pub async fn search_start(
    searches: State<'_, Arc<Searches>>,
    session: Option<SessionId>,
    folder: String,
    query: String,
    hidden: bool,
    events: Channel<SearchEvent>,
) -> CommandResult<SearchId> {
    let query = NameQuery::new(&query).ok_or_else(|| failed("informe o que buscar"))?;
    let request = SearchRequest {
        place: session,
        folder,
        query,
        hidden,
    };
    Ok(searches
        .start(request, Arc::new(SearchChannel(events)))
        .await?)
}

#[tauri::command]
pub fn search_cancel(searches: State<'_, Arc<Searches>>, id: SearchId) {
    searches.cancel(id);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileGroupDto {
    id: &'static str,
    extensions: &'static [&'static str],
    /// Sem um programa escolhido, abre no padrão do sistema, e não em um editor de texto.
    opens_by_default: bool,
}

/// Tipos de arquivo que podem ter um programa próprio.
#[tauri::command]
pub fn file_groups() -> Vec<FileGroupDto> {
    let groups = FileGroup::ALL.into_iter().map(|group| FileGroupDto {
        id: match group {
            FileGroup::Text => "text",
            FileGroup::Image => "image",
            FileGroup::Pdf => "pdf",
            FileGroup::Media => "media",
            FileGroup::Document => "document",
        },
        extensions: group.extensions(),
        opens_by_default: group.opens_by_default(),
    });
    groups.collect()
}

#[derive(Serialize)]
pub struct ProgramDto {
    name: String,
    path: PathBuf,
    confined: bool,
}

#[derive(Serialize)]
pub struct ProgramListDto {
    suited: Vec<ProgramDto>,
    others: Vec<ProgramDto>,
}

/// Programas instalados, separando os que abrem alguma das extensões.
#[tauri::command(async)]
pub fn program_list(
    programs: State<'_, Arc<dyn Programs>>,
    extensions: Vec<String>,
) -> ProgramListDto {
    // O texto vira parte de um caminho do registro do Windows.
    let safe = |e: &String| !e.is_empty() && e.chars().all(|c| !matches!(c, '\\' | '/' | '.'));
    let extensions: Vec<_> = extensions.into_iter().filter(safe).collect();
    let list = programs.list(&extensions);
    let dto = |programs: Vec<Program>| {
        let programs = programs.into_iter().map(|p| ProgramDto {
            name: p.name,
            path: p.path,
            confined: p.confined,
        });
        programs.collect()
    };
    ProgramListDto {
        suited: dto(list.suited),
        others: dto(list.others),
    }
}

/// `program` é o escolhido nos ajustes ou na hora; sem ele, vale o do sistema.
#[tauri::command]
pub async fn edit_open(
    edits: State<'_, Arc<Edits>>,
    session: SessionId,
    path: String,
    program: Option<PathBuf>,
) -> CommandResult<EditDto> {
    Ok(edits.open(session, &path, program).await?.into())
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
