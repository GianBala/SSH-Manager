//! Arquivos do servidor abertos em programas deste computador.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshm_domain::file_group::FileGroup;
use sshm_domain::files::EntryKind;
use sshm_domain::host::HostId;
use thiserror::Error;

use crate::files::{Files, FilesError, about};
use crate::ports::{Attributes, FileError, FileSystem, OpenFileError, Programs, UserInterface};
use crate::terminal_sessions::{SessionId, TerminalSessions};
use crate::transfers::copy_file;
use crate::{blocking, lock};

/// O arquivo vai e volta inteiro, e editores de texto engasgam bem antes de um visualizador.
const MAX_TEXT: u64 = 20 * 1024 * 1024;
const MAX_OTHER: u64 = 100 * 1024 * 1024;
const CHECK_EVERY: Duration = Duration::from_secs(1);

pub type EditId = u64;

#[derive(Debug, Error)]
pub enum EditError {
    #[error(transparent)]
    Files(#[from] FilesError),
    #[error("só arquivos podem ser abertos")]
    NotAFile,
    #[error("este arquivo passa de {} MB; baixe-o para abrir", .0 / 1024 / 1024)]
    TooBig(u64),
    #[error(transparent)]
    Program(#[from] OpenFileError),
    /// Enviar agora apagaria a mudança feita por outra pessoa.
    #[error("o arquivo mudou no servidor depois que você o abriu")]
    ChangedOnServer,
    #[error("esta edição já foi encerrada")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditStatus {
    pub id: EditId,
    pub name: String,
    pub path: String,
    /// Há algo salvo no editor que ainda não foi enviado.
    pub changed: bool,
}

type Stamp = (u64, Option<u64>);

/// Fica ao lado da pasta de cada cópia e diz como ela estava quando era igual ao original. Se o
/// aplicativo terminar sem fechar a edição, é o que permite apagar a cópia depois sem perder nada.
const RECORD: &str = ".estado";
/// Um registro tem só um nome e dois números.
const MAX_RECORD: usize = 4096;

fn record_text(name: &str, (size, modified): Stamp) -> String {
    let modified = modified.map_or(String::new(), |m| m.to_string());
    format!("{size} {modified}\n{name}")
}

fn read_record(text: &str) -> Option<(String, Stamp)> {
    let (stamp, name) = text.split_once('\n')?;
    let (size, modified) = stamp.split_once(' ')?;
    let modified = match modified {
        "" => None,
        modified => Some(modified.parse().ok()?),
    };
    // Um nome com barra levaria para fora da pasta.
    let safe = !name.is_empty() && name != ".." && !name.contains(['/', '\\']);
    safe.then_some((name.to_owned(), (size.parse().ok()?, modified)))
}

struct Edit {
    host: HostId,
    path: String,
    name: String,
    /// Pasta só desta edição, com a cópia dentro.
    folder: String,
    copy: String,
    /// Como a cópia e o original estavam na última vez em que eram iguais.
    synced: Stamp,
    original: Stamp,
    changed: bool,
    /// Como a cópia estava na última vez em que foi olhada.
    seen: Option<Stamp>,
    watcher: Option<tokio::task::AbortHandle>,
}

impl Edit {
    fn status(&self, id: EditId) -> EditStatus {
        EditStatus {
            id,
            name: self.name.clone(),
            path: self.path.clone(),
            changed: self.changed,
        }
    }
}

type OpenEdits = Arc<Mutex<HashMap<EditId, Edit>>>;

pub struct Edits {
    sessions: Arc<TerminalSessions>,
    files: Arc<Files>,
    programs: Arc<dyn Programs>,
    ui: Arc<dyn UserInterface>,
    /// Onde ficam as cópias. Precisa ser uma pasta só do usuário.
    folder: String,
    open: OpenEdits,
    next_id: AtomicU64,
}

impl Edits {
    pub fn new(
        sessions: Arc<TerminalSessions>,
        files: Arc<Files>,
        programs: Arc<dyn Programs>,
        ui: Arc<dyn UserInterface>,
        folder: &Path,
    ) -> Self {
        Self {
            sessions,
            files,
            programs,
            ui,
            folder: folder.to_string_lossy().into_owned(),
            open: OpenEdits::default(),
            next_id: AtomicU64::new(1),
        }
    }

    /// Baixa uma cópia, abre em um programa e passa a acompanhar o que for salvo. Sem `program`,
    /// vale o padrão do sistema ou, no que ele poderia executar, um editor de texto.
    pub async fn open(
        &self,
        session: SessionId,
        path: &str,
        program: Option<PathBuf>,
    ) -> Result<EditStatus, EditError> {
        let host = self.sessions.host(session).map_err(FilesError::from)?;
        // Abrir de novo não pode jogar fora o que foi salvo e ainda não foi enviado.
        let pending = lock(&self.open)
            .iter()
            .find(|(_, e)| e.changed && e.host == host && e.path == path)
            .map(|(id, e)| (e.status(*id), e.copy.clone()));
        if let Some((status, copy)) = pending {
            self.show(copy, program).await?;
            return Ok(status);
        }

        let remote = self.files.at(Some(session)).await?;
        let original = remote.stat(path).await.map_err(about(path))?;
        if original.kind != EntryKind::File {
            return Err(EditError::NotAFile);
        }
        let limit = match FileGroup::of(path) {
            FileGroup::Text => MAX_TEXT,
            _ => MAX_OTHER,
        };
        if original.size > limit {
            return Err(EditError::TooBig(limit));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let local = self.files.local();
        let name = local.adapt_name(path.rsplit('/').next().unwrap_or(path));
        let folder = self.new_folder(local.as_ref()).await?;
        let copy = local.join(&folder, &name);
        // O tamanho é o que o servidor disse, e a leitura pode trazer mais.
        let (mut read, mut too_big) = (0, false);
        let copied = copy_file(
            remote.as_ref(),
            local.as_ref(),
            path,
            &copy,
            &Attributes {
                downloaded: true,
                ..Attributes::default()
            },
            std::future::pending(),
            |bytes| {
                read += bytes;
                too_big = read > limit;
                if too_big {
                    return Err(FileError::Cancelled);
                }
                Ok(())
            },
        )
        .await;
        if let Err(error) = copied {
            let _ = local.remove_folder(&folder).await;
            return Err(if too_big {
                EditError::TooBig(limit)
            } else {
                about(path)(error).into()
            });
        }
        let synced = local.stat(&copy).await.map_err(about(&copy))?.stamp();
        record(local.as_ref(), &folder, &name, synced).await;
        let edit = Edit {
            host,
            path: path.to_owned(),
            name,
            folder,
            copy: copy.clone(),
            synced,
            original: original.stamp(),
            changed: false,
            seen: None,
            watcher: None,
        };
        let status = edit.status(id);
        lock(&self.open).insert(id, edit);
        if let Err(error) = self.show(copy, program).await {
            self.close(id).await;
            return Err(error);
        }
        let watcher = tokio::spawn(watch(
            id,
            Arc::clone(&self.open),
            local,
            Arc::clone(&self.ui),
        ));
        if let Some(edit) = lock(&self.open).get_mut(&id) {
            edit.watcher = Some(watcher.abort_handle());
        }
        Ok(status)
    }

    /// Envia a cópia salva. A sessão pode ser outra, se a primeira caiu, mas do mesmo host.
    pub async fn send(
        &self,
        id: EditId,
        session: SessionId,
        overwrite: bool,
    ) -> Result<(), EditError> {
        let host = self.sessions.host(session).map_err(FilesError::from)?;
        let (path, copy, original) = lock(&self.open)
            .get(&id)
            .filter(|e| e.host == host)
            .map(|e| (e.path.clone(), e.copy.clone(), e.original))
            .ok_or(EditError::Unknown)?;
        let remote = self.files.at(Some(session)).await?;
        let local = self.files.local();
        if !overwrite {
            match remote.stat(&path).await {
                Ok(now) if now.stamp() != original => return Err(EditError::ChangedOnServer),
                Ok(_) | Err(FileError::NotFound) => {}
                Err(error) => return Err(about(&path)(error).into()),
            }
        }
        // Antes de ler: se o editor salvar durante o envio, a mudança continua pendente.
        let sent_stamp = local.stat(&copy).await.map_err(about(&copy))?.stamp();
        if let Some(edit) = lock(&self.open).get_mut(&id) {
            edit.seen = Some(sent_stamp);
        }
        copy_file(
            local.as_ref(),
            remote.as_ref(),
            &copy,
            &path,
            &Attributes::default(),
            std::future::pending(),
            |_| Ok(()),
        )
        .await
        .map_err(about(&path))?;
        let original = remote.stat(&path).await.map_err(about(&path))?.stamp();
        let sent = lock(&self.open).get_mut(&id).map(|edit| {
            edit.synced = sent_stamp;
            edit.original = original;
            edit.changed = edit.seen != Some(sent_stamp);
            (edit.status(id), edit.folder.clone())
        });
        if let Some((status, folder)) = sent {
            record(local.as_ref(), &folder, &status.name, sent_stamp).await;
            self.ui.edit_changed(status);
        }
        Ok(())
    }

    /// Deixa de acompanhar. A cópia é apagada, a não ser que tenha algo que não foi enviado.
    pub async fn close(&self, id: EditId) {
        let Some(edit) = lock(&self.open).remove(&id) else {
            return;
        };
        if let Some(watcher) = &edit.watcher {
            watcher.abort();
        }
        let local = self.files.local();
        discard(local.as_ref(), &edit.folder, &edit.copy, edit.synced).await;
    }

    /// Apaga as cópias que uma execução anterior deixou, como em uma queda de energia. As que têm
    /// algo que não foi enviado ficam. Nenhuma outra cópia do aplicativo pode estar aberta.
    pub async fn sweep(&self) {
        let local = self.files.local();
        let Ok(entries) = local.list(&self.folder).await else {
            return;
        };
        for entry in entries.iter().filter(|e| e.kind == EntryKind::File) {
            let Some(number) = entry.name.strip_suffix(RECORD) else {
                continue;
            };
            let path = local.join(&self.folder, &entry.name);
            let text = read_small(local.as_ref(), &path).await;
            // Sem saber como a cópia era, ela fica.
            let Some((name, synced)) = text.as_deref().and_then(read_record) else {
                continue;
            };
            let folder = local.join(&self.folder, number);
            let copy = local.join(&folder, &name);
            discard(local.as_ref(), &folder, &copy, synced).await;
        }
    }

    pub async fn close_all(&self) {
        let ids: Vec<_> = lock(&self.open).keys().copied().collect();
        for id in ids {
            self.close(id).await;
        }
    }

    async fn show(&self, copy: String, program: Option<PathBuf>) -> Result<(), EditError> {
        let programs = Arc::clone(&self.programs);
        let opened = blocking(move || {
            let file = Path::new(&copy);
            // Pelo nome da cópia, que é o que o sistema verá.
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            match program {
                Some(program) => programs.open_with(file, &program),
                None if FileGroup::of(&name).opens_by_default() => programs.open_by_default(file),
                None => programs.open_as_text(file),
            }
        });
        Ok(opened
            .await
            .inspect_err(|e| log::warn!("abrir arquivo: {e}"))?)
    }

    /// Cria uma pasta que nenhuma outra edição use, nem as de uma execução anterior.
    async fn new_folder(&self, local: &dyn FileSystem) -> Result<String, FilesError> {
        let mut number = 1;
        loop {
            let folder = local.join(&self.folder, &number.to_string());
            match local.create_folder(&folder).await {
                Ok(()) => return Ok(folder),
                Err(FileError::AlreadyExists) => number += 1,
                Err(error) => return Err(about(&folder)(error)),
            }
        }
    }
}

fn record_path(folder: &str) -> String {
    format!("{folder}{RECORD}")
}

/// Sem o registro, a cópia só deixa de ser apagada na próxima abertura, se esta não terminar bem.
async fn record(local: &dyn FileSystem, folder: &str, name: &str, synced: Stamp) {
    let written = async {
        let path = record_path(folder);
        let mut writer = local.write(&path, &Attributes::default()).await?;
        writer.write(record_text(name, synced).as_bytes()).await?;
        writer.finish().await
    };
    if let Err(error) = written.await {
        log::warn!("registro da cópia aberta: {}", error.summary());
    }
}

async fn read_small(local: &dyn FileSystem, path: &str) -> Option<String> {
    let mut reader = local.read(path).await.ok()?;
    let mut bytes = Vec::new();
    while let Some(data) = reader.next().await.ok()? {
        bytes.extend(data);
        if bytes.len() > MAX_RECORD {
            return None;
        }
    }
    String::from_utf8(bytes).ok()
}

/// Apaga a cópia, a não ser que ela tenha mudado desde que era igual ao original.
async fn discard(local: &dyn FileSystem, folder: &str, copy: &str, synced: Stamp) {
    match local.stat(copy).await {
        Ok(now) if now.stamp() != synced => return,
        // Um programa ainda pode estar com ela aberta; o registro permite tentar de novo depois.
        Ok(_) if local.remove_file(copy).await.is_err() => return,
        Ok(_) | Err(FileError::NotFound) => {}
        Err(_) => return,
    }
    // Alguns editores deixam arquivos de apoio ao lado; nesse caso a pasta fica.
    let _ = local.remove_folder(folder).await;
    let _ = local.remove_file(&record_path(folder)).await;
}

/// Avisa a tela quando a cópia for salva. Editores que trocam o arquivo por outro também
/// são percebidos, porque só o caminho importa.
async fn watch(
    id: EditId,
    open: OpenEdits,
    local: Arc<dyn FileSystem>,
    ui: Arc<dyn UserInterface>,
) {
    loop {
        tokio::time::sleep(CHECK_EVERY).await;
        let Some(copy) = lock(&open).get(&id).map(|e| e.copy.clone()) else {
            return;
        };
        // Some por um instante enquanto alguns editores salvam.
        let Ok(now) = local.stat(&copy).await.map(|e| e.stamp()) else {
            continue;
        };
        let status = {
            let mut open = lock(&open);
            let Some(edit) = open.get_mut(&id) else {
                return;
            };
            let news = now != edit.synced && edit.seen != Some(now);
            edit.seen = Some(now);
            news.then(|| {
                edit.changed = true;
                edit.status(id)
            })
        };
        if let Some(status) = status {
            ui.edit_changed(status);
        }
    }
}

#[cfg(test)]
#[path = "edits_tests.rs"]
mod tests;
