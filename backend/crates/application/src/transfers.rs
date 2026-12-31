//! Envio e recebimento de arquivos e pastas, com progresso e cancelamento.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshm_domain::files::{Entry, EntryKind, numbered};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;

use crate::files::{Files, FilesError, PARALLEL, about};
use crate::lock;
use crate::ports::{Attributes, FileError, FileSystem, UserInterface};
use crate::terminal_sessions::SessionId;

/// Transferências ao mesmo tempo; as demais esperam a vez.
const SIMULTANEOUS: usize = 3;
const REPORT_EVERY: Duration = Duration::from_millis(100);

pub type TransferId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Upload,
    Download,
}

/// O que fazer quando já existe algo com o mesmo nome no destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConflict {
    /// Troca os arquivos. Pastas são mescladas: o que só existe no destino continua lá.
    Replace,
    KeepBoth,
    Skip,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub session: SessionId,
    pub direction: Direction,
    pub sources: Vec<String>,
    /// Pasta de destino, do outro lado.
    pub folder: String,
    pub on_conflict: OnConflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferState {
    /// Na fila, ou contando os arquivos.
    Preparing,
    Running,
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferStatus {
    pub id: TransferId,
    pub session: SessionId,
    pub direction: Direction,
    /// Nome do primeiro item, e quantos foram pedidos.
    pub name: String,
    pub items: usize,
    pub folder: String,
    pub state: TransferState,
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_files: usize,
    pub done_files: usize,
    /// Itens deixados de lado: links para pastas e arquivos especiais.
    pub skipped: usize,
    /// Arquivos que não puderam ser copiados. O motivo do primeiro está em `error`.
    pub failed_files: usize,
    pub error: Option<String>,
}

pub struct Transfers {
    files: Arc<Files>,
    ui: Arc<dyn UserInterface>,
    next_id: AtomicU64,
    turns: Arc<Semaphore>,
    /// Transferências em andamento e como cancelá-las.
    running: Arc<Mutex<HashMap<TransferId, watch::Sender<bool>>>>,
}

impl Transfers {
    pub fn new(files: Arc<Files>, ui: Arc<dyn UserInterface>) -> Self {
        Self {
            files,
            ui,
            next_id: AtomicU64::new(1),
            turns: Arc::new(Semaphore::new(SIMULTANEOUS)),
            running: Arc::default(),
        }
    }

    /// Nomes que já existem no destino, para perguntar antes de começar.
    pub async fn conflicts(&self, request: &Request) -> Result<Vec<String>, FilesError> {
        let (_, to) = self.sides(request).await?;
        let mut names = Vec::new();
        for source in &request.sources {
            let name = to.adapt_name(base_name(source));
            let path = to.join(&request.folder, &name);
            if exists(to.as_ref(), &path).await.map_err(about(&path))? {
                names.push(name);
            }
        }
        Ok(names)
    }

    pub async fn start(&self, request: Request) -> Result<TransferId, FilesError> {
        let (from, to) = self.sides(&request).await?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (cancel, cancelled) = watch::channel(false);
        lock(&self.running).insert(id, cancel);
        let status = TransferStatus {
            id,
            session: request.session,
            direction: request.direction,
            name: request
                .sources
                .first()
                .map(|s| base_name(s).to_owned())
                .unwrap_or_default(),
            items: request.sources.len(),
            folder: request.folder.clone(),
            state: TransferState::Preparing,
            total_bytes: 0,
            done_bytes: 0,
            total_files: 0,
            done_files: 0,
            skipped: 0,
            failed_files: 0,
            error: None,
        };
        let job = Arc::new(Job {
            from,
            to,
            cancelled,
            status: Mutex::new(status),
        });
        let (ui, turns) = (Arc::clone(&self.ui), Arc::clone(&self.turns));
        let running = Arc::clone(&self.running);
        tokio::spawn(async move {
            ui.transfer_changed(job.snapshot());
            let work = async {
                let _turn = tokio::select! {
                    turn = turns.acquire() => turn,
                    () = job.cancellation() => return Err(FileError::Cancelled),
                };
                job.run(&request).await
            };
            let mut ticks = tokio::time::interval(REPORT_EVERY);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tokio::pin!(work);
            let result = loop {
                tokio::select! {
                    result = &mut work => break result,
                    _ = ticks.tick() => ui.transfer_changed(job.snapshot()),
                }
            };
            lock(&running).remove(&id);
            let reason = result.as_ref().err().map(FileError::summary);
            job.finish(result);
            record(&job.snapshot(), reason);
            ui.transfer_changed(job.snapshot());
        });
        Ok(id)
    }

    pub fn cancel(&self, id: TransferId) {
        if let Some(cancel) = lock(&self.running).get(&id) {
            cancel.send_replace(true);
        }
    }

    pub fn cancel_all(&self) {
        for cancel in lock(&self.running).values() {
            cancel.send_replace(true);
        }
    }

    async fn sides(
        &self,
        request: &Request,
    ) -> Result<(Arc<dyn FileSystem>, Arc<dyn FileSystem>), FilesError> {
        let remote = self.files.at(Some(request.session)).await?;
        let local = self.files.local();
        Ok(match request.direction {
            Direction::Upload => (local, remote),
            Direction::Download => (remote, local),
        })
    }
}

/// Anota o resultado sem citar nomes de arquivos.
fn record(status: &TransferStatus, reason: Option<String>) {
    let what = match status.direction {
        Direction::Upload => "envio",
        Direction::Download => "recebimento",
    };
    let (done, total) = (status.done_files, status.total_files);
    match (status.state, reason) {
        (TransferState::Failed, Some(reason)) => {
            log::warn!("{what}: interrompido após {done} de {total} arquivos: {reason}");
        }
        (TransferState::Failed, None) => {
            log::warn!(
                "{what}: {} de {total} arquivos falharam",
                status.failed_files
            );
        }
        (TransferState::Cancelled, _) => log::info!("{what}: cancelado"),
        _ => log::info!("{what}: {done} arquivos, {} bytes", status.done_bytes),
    }
}

/// Último nome de um caminho de qualquer um dos sistemas.
fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    // Uma barra invertida é um caractere comum nos nomes do Unix.
    let separators: &[char] = if trimmed.starts_with('/') {
        &['/']
    } else {
        &['/', '\\']
    };
    trimmed.rsplit(separators).next().unwrap_or(trimmed)
}

/// Enxerga também um link quebrado, que ocupa o nome.
async fn exists(files: &dyn FileSystem, path: &str) -> Result<bool, FileError> {
    match files.inspect(path).await {
        Ok(_) => Ok(true),
        Err(FileError::NotFound) => Ok(false),
        Err(error) => Err(error),
    }
}

struct FileCopy {
    from: String,
    to: String,
    entry: Entry,
}

struct Job {
    from: Arc<dyn FileSystem>,
    to: Arc<dyn FileSystem>,
    cancelled: watch::Receiver<bool>,
    status: Mutex<TransferStatus>,
}

impl Job {
    fn snapshot(&self) -> TransferStatus {
        lock(&self.status).clone()
    }

    fn update(&self, change: impl FnOnce(&mut TransferStatus)) {
        change(&mut lock(&self.status));
    }

    async fn cancellation(&self) {
        let mut cancelled = self.cancelled.clone();
        if cancelled.wait_for(|c| *c).await.is_err() {
            // Ninguém mais pode cancelar.
            std::future::pending::<()>().await;
        }
    }

    fn check(&self) -> Result<(), FileError> {
        if *self.cancelled.borrow() {
            Err(FileError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn fail(&self, path: &str, error: FileError) {
        let message = about(path)(error).to_string();
        self.update(|s| {
            s.failed_files += 1;
            s.error.get_or_insert(message);
        });
    }

    fn finish(&self, result: Result<(), FileError>) {
        self.update(|s| {
            s.state = match result {
                Err(FileError::Cancelled) => TransferState::Cancelled,
                Err(error) => {
                    // O que derrubou a transferência importa mais que uma falha isolada anterior.
                    s.error = Some(error.to_string());
                    TransferState::Failed
                }
                Ok(()) if s.failed_files > 0 => TransferState::Failed,
                Ok(()) => TransferState::Done,
            }
        });
    }

    async fn run(self: &Arc<Self>, request: &Request) -> Result<(), FileError> {
        let copies = self.plan(request).await?;
        self.update(|s| {
            s.state = TransferState::Running;
            s.total_files = copies.len();
        });
        let mut running = JoinSet::new();
        for copy in copies {
            if running.len() >= PARALLEL {
                Self::settle(running.join_next().await)?;
            }
            self.check()?;
            let job = Arc::clone(self);
            running.spawn(async move { job.copy(copy).await });
        }
        while !running.is_empty() {
            Self::settle(running.join_next().await)?;
        }
        Ok(())
    }

    fn settle(
        result: Option<Result<Result<(), FileError>, tokio::task::JoinError>>,
    ) -> Result<(), FileError> {
        match result {
            Some(Ok(result)) => result,
            Some(Err(error)) if error.is_panic() => {
                std::panic::resume_unwind(error.into_panic());
            }
            _ => Ok(()),
        }
    }

    /// Cria as pastas no destino e lista os arquivos a copiar.
    async fn plan(&self, request: &Request) -> Result<Vec<FileCopy>, FileError> {
        let mut copies = Vec::new();
        let mut folders = VecDeque::new();
        let mut used = HashSet::new();
        for source in &request.sources {
            self.check()?;
            let entry = match self.from.stat(source).await {
                Ok(entry) => entry,
                Err(error) => {
                    self.tolerate(source, error)?;
                    continue;
                }
            };
            let mut name = self.free_name(base_name(source), &mut used);
            let mut to = self.to.join(&request.folder, &name);
            if exists(self.to.as_ref(), &to).await? {
                match request.on_conflict {
                    OnConflict::Skip => continue,
                    OnConflict::Replace => {}
                    OnConflict::KeepBoth => {
                        let original = name.clone();
                        let mut number = 2;
                        while exists(self.to.as_ref(), &to).await? {
                            name = numbered(&original, number);
                            to = self.to.join(&request.folder, &name);
                            number += 1;
                        }
                        used.insert(self.key(&name));
                    }
                }
            }
            match entry.kind {
                EntryKind::Folder => folders.push_back((source.clone(), to)),
                EntryKind::File => self.add(&mut copies, source.clone(), to, entry),
                EntryKind::Other => self.update(|s| s.skipped += 1),
            }
        }
        while let Some((from, to)) = folders.pop_front() {
            self.check()?;
            let entries = match self.prepare_folder(&from, &to).await {
                Ok(entries) => entries,
                Err(error) => {
                    self.tolerate(&from, error)?;
                    continue;
                }
            };
            let mut used = HashSet::new();
            for entry in entries {
                let source = self.from.join(&from, &entry.name);
                let target = self.to.join(&to, &self.free_name(&entry.name, &mut used));
                match entry.kind {
                    // Seguir um link para pasta poderia dar voltas sem fim.
                    EntryKind::Folder if entry.link => self.update(|s| s.skipped += 1),
                    EntryKind::Folder => folders.push_back((source, target)),
                    EntryKind::File => self.add(&mut copies, source, target, entry),
                    EntryKind::Other => self.update(|s| s.skipped += 1),
                }
            }
        }
        Ok(copies)
    }

    async fn prepare_folder(&self, from: &str, to: &str) -> Result<Vec<Entry>, FileError> {
        let entries = self.from.list(from).await?;
        match self.to.create_folder(to).await {
            Ok(()) => Ok(entries),
            // Já existir só é um problema se não for uma pasta.
            Err(error) => match self.to.stat(to).await {
                Ok(existing) if existing.kind == EntryKind::Folder => Ok(entries),
                Ok(_) => Err(FileError::AlreadyExists),
                Err(_) => Err(error),
            },
        }
    }

    fn add(&self, copies: &mut Vec<FileCopy>, from: String, to: String, entry: Entry) {
        self.update(|s| {
            s.total_files += 1;
            s.total_bytes += entry.size;
        });
        copies.push(FileCopy { from, to, entry });
    }

    /// Um arquivo com problema não impede os outros, mas a queda da conexão sim.
    fn tolerate(&self, path: &str, error: FileError) -> Result<(), FileError> {
        match error {
            FileError::Cancelled | FileError::Closed => Err(error),
            error => {
                self.fail(path, error);
                Ok(())
            }
        }
    }

    fn key(&self, name: &str) -> String {
        if self.to.ignores_case() {
            name.to_lowercase()
        } else {
            name.to_owned()
        }
    }

    /// Nome aceito pelo destino e diferente dos outros da mesma cópia. `Makefile` e `makefile`
    /// convivem em uma pasta do Linux, mas no Windows um apagaria o outro.
    fn free_name(&self, name: &str, used: &mut HashSet<String>) -> String {
        let adapted = self.to.adapt_name(name);
        let mut free = adapted.clone();
        let mut number = 2;
        while !used.insert(self.key(&free)) {
            free = numbered(&adapted, number);
            number += 1;
        }
        free
    }

    async fn copy(&self, copy: FileCopy) -> Result<(), FileError> {
        let mut copied = 0;
        let downloaded = lock(&self.status).direction == Direction::Download;
        let result = copy_file(
            self.from.as_ref(),
            self.to.as_ref(),
            &copy.from,
            &copy.to,
            &Attributes {
                modified: copy.entry.modified,
                mode: copy.entry.mode,
                downloaded,
            },
            self.cancellation(),
            |bytes| {
                copied += bytes;
                self.update(|s| s.done_bytes += bytes);
                Ok(())
            },
        )
        .await;
        match result {
            Ok(()) => {
                // O arquivo pode ter crescido ou diminuído desde a contagem.
                self.update(|s| {
                    s.done_files += 1;
                    s.total_bytes = (s.total_bytes + copied).saturating_sub(copy.entry.size);
                });
                Ok(())
            }
            Err(error) => {
                self.update(|s| s.done_bytes = s.done_bytes.saturating_sub(copied));
                self.tolerate(&copy.from, error)
            }
        }
    }
}

/// Copia um arquivo. O destino só aparece, ou só é trocado, quando a cópia está completa.
pub(crate) async fn copy_file(
    from: &dyn FileSystem,
    to: &dyn FileSystem,
    source: &str,
    target: &str,
    attributes: &Attributes,
    cancelled: impl Future<Output = ()>,
    // Chamado a cada pedaço. Um erro interrompe a cópia.
    mut progress: impl FnMut(u64) -> Result<(), FileError>,
) -> Result<(), FileError> {
    tokio::pin!(cancelled);
    let mut reader = from.read(source).await?;
    let mut writer = to.write(target, attributes).await?;
    let result = async {
        while let Some(data) = reader.next().await? {
            progress(data.len() as u64)?;
            writer.write(&data).await?;
        }
        Ok(())
    };
    let result = tokio::select! {
        result = result => result,
        () = &mut cancelled => Err(FileError::Cancelled),
    };
    match result {
        Ok(()) => writer.finish().await,
        Err(error) => {
            writer.discard().await;
            Err(error)
        }
    }
}

#[cfg(test)]
#[path = "transfers_tests.rs"]
mod tests;
