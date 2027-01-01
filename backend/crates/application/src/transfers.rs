//! Cópia de arquivos e pastas entre este computador e os servidores, com progresso e cancelamento.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshm_domain::files::{Entry, EntryKind, numbered};
use sshm_domain::host::HostId;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;

use crate::files::{Files, FilesError, PARALLEL, about};
use crate::lock;
use crate::ports::{Attributes, FileError, FileSystem, UserInterface};
use crate::terminal_sessions::SessionId;

/// Transferências ao mesmo tempo; as demais esperam a vez.
const SIMULTANEOUS: usize = 3;
const REPORT_EVERY: Duration = Duration::from_millis(100);
/// As que falharam há mais tempo não podem mais ser repetidas.
const MAX_FAILED: usize = 20;

pub type TransferId = u64;

/// O que fazer quando já existe algo com o mesmo nome no destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConflict {
    /// Troca os arquivos. Pastas são mescladas: o que só existe no destino continua lá.
    Replace,
    KeepBoth,
    Skip,
}

/// Um lado de uma cópia: o servidor de uma sessão ou, sem sessão, este computador.
pub type Place = Option<SessionId>;

#[derive(Debug, Clone)]
pub struct Request {
    pub from: Place,
    /// Entre dois servidores, os dados passam por este computador, sem ir para o disco.
    pub to: Place,
    pub sources: Vec<String>,
    /// Pasta de destino.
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
    pub from: Place,
    pub to: Place,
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

/// O nome que um item recebeu no destino.
struct Placed {
    name: String,
    /// Só vale para uma nova tentativa se foi esta transferência que o criou.
    created: bool,
}

/// Pelo caminho de origem de cada item pedido.
type Placements = HashMap<String, Placed>;

/// De onde e para onde. As sessões mudam a cada conexão, e os hosts não.
type Hosts = (Option<HostId>, Option<HostId>);

/// O que é preciso para repetir uma transferência que falhou.
struct Attempt {
    hosts: Hosts,
    request: Request,
    placements: Placements,
}

pub struct Transfers {
    files: Arc<Files>,
    ui: Arc<dyn UserInterface>,
    next_id: AtomicU64,
    turns: Arc<Semaphore>,
    /// Transferências em andamento e como cancelá-las.
    running: Arc<Mutex<HashMap<TransferId, watch::Sender<bool>>>>,
    failed: Arc<Mutex<VecDeque<(TransferId, Attempt)>>>,
}

impl Transfers {
    pub fn new(files: Arc<Files>, ui: Arc<dyn UserInterface>) -> Self {
        Self {
            files,
            ui,
            next_id: AtomicU64::new(1),
            turns: Arc::new(Semaphore::new(SIMULTANEOUS)),
            running: Arc::default(),
            failed: Arc::default(),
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
        let sides = self.sides(&request).await?;
        let attempt = Attempt {
            hosts: self.hosts(request.from, request.to)?,
            request,
            placements: Placements::new(),
        };
        Ok(self.launch(attempt, sides))
    }

    /// Repete uma transferência que falhou, com a mesma escolha para os nomes repetidos. O que ela
    /// já criou no destino é completado. As sessões podem ser outras, mas dos mesmos hosts.
    pub async fn retry(
        &self,
        id: TransferId,
        from: Place,
        to: Place,
    ) -> Result<TransferId, FilesError> {
        let hosts = self.hosts(from, to)?;
        let known = |failed: &VecDeque<(TransferId, Attempt)>| {
            failed
                .iter()
                .position(|(i, a)| *i == id && a.hosts == hosts)
        };
        let mut request = {
            let failed = lock(&self.failed);
            let at = known(&failed).ok_or(FilesError::CannotRetry)?;
            failed[at].1.request.clone()
        };
        (request.from, request.to) = (from, to);
        // Sem conexão, ela continua podendo ser repetida.
        let sides = self.sides(&request).await?;
        let (_, attempt) = {
            let mut failed = lock(&self.failed);
            let at = known(&failed).ok_or(FilesError::CannotRetry)?;
            failed.remove(at).ok_or(FilesError::CannotRetry)?
        };
        Ok(self.launch(Attempt { request, ..attempt }, sides))
    }

    fn launch(&self, attempt: Attempt, (from, to): Sides) -> TransferId {
        let Attempt {
            hosts,
            request,
            placements,
        } = attempt;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (cancel, cancelled) = watch::channel(false);
        lock(&self.running).insert(id, cancel);
        let status = TransferStatus {
            id,
            from: request.from,
            to: request.to,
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
            placements: Mutex::new(placements),
        });
        let failed = Arc::clone(&self.failed);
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
            let status = job.snapshot();
            record(&status, reason);
            if status.state == TransferState::Failed {
                let mut failed = lock(&failed);
                let attempt = Attempt {
                    hosts,
                    request: request.clone(),
                    placements: std::mem::take(&mut *lock(&job.placements)),
                };
                failed.push_back((id, attempt));
                if failed.len() > MAX_FAILED {
                    failed.pop_front();
                }
            }
            ui.transfer_changed(status);
        });
        id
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

    async fn sides(&self, request: &Request) -> Result<Sides, FilesError> {
        let from = self.files.at(request.from).await?;
        let to = self.files.at(request.to).await?;
        if self.files.same(request.from, request.to)? {
            for source in &request.sources {
                check_apart(from.as_ref(), source, &request.folder)?;
            }
        }
        Ok((from, to))
    }

    fn hosts(&self, from: Place, to: Place) -> Result<Hosts, FilesError> {
        Ok((self.files.host(from)?, self.files.host(to)?))
    }
}

/// De onde e para onde se copia.
type Sides = (Arc<dyn FileSystem>, Arc<dyn FileSystem>);

/// No mesmo computador, algo não pode ir para a pasta em que já está, nem uma pasta para dentro dela.
fn check_apart(files: &dyn FileSystem, source: &str, folder: &str) -> Result<(), FilesError> {
    let same_case = |path: &str| {
        if files.ignores_case() {
            path.to_lowercase()
        } else {
            path.to_owned()
        }
    };
    let (source, folder) = (same_case(source), same_case(folder));
    let source = source.trim_end_matches(['/', '\\']);
    let inside = folder.strip_prefix(source);
    if inside.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\'])) {
        return Err(FilesError::IntoItself);
    }
    if files.parent(source).is_some_and(|parent| parent == folder) {
        return Err(FilesError::SamePlace);
    }
    Ok(())
}

/// Anota o resultado sem citar nomes de arquivos.
fn record(status: &TransferStatus, reason: Option<String>) {
    let what = match (status.from, status.to) {
        (None, _) => "envio",
        (Some(_), None) => "recebimento",
        (Some(_), Some(_)) => "cópia entre servidores",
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
    /// Posição da pasta que o contém, se ela também é copiada.
    folder: Option<usize>,
}

struct FolderCopy {
    from: String,
    to: String,
    parent: Option<usize>,
    /// Existe no destino. Sem ela, o que há dentro não tem para onde ir.
    ready: bool,
}

impl FolderCopy {
    fn new(from: String, to: String, parent: Option<usize>) -> Self {
        Self {
            from,
            to,
            parent,
            ready: true,
        }
    }
}

struct Job {
    from: Arc<dyn FileSystem>,
    to: Arc<dyn FileSystem>,
    cancelled: watch::Receiver<bool>,
    status: Mutex<TransferStatus>,
    placements: Mutex<Placements>,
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
        let mut result = Ok(());
        for copy in copies {
            if running.len() >= PARALLEL {
                result = Self::settle(running.join_next().await);
            }
            result = result.and_then(|()| self.check());
            if result.is_err() {
                break;
            }
            let job = Arc::clone(self);
            running.spawn(async move { job.copy(copy).await });
        }
        // Mesmo depois de uma falha: cada cópia precisa apagar o arquivo parcial que criou.
        while !running.is_empty() {
            let last = Self::settle(running.join_next().await);
            result = result.and(last);
        }
        result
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

    /// Lista os arquivos a copiar e cria as pastas no destino.
    async fn plan(&self, request: &Request) -> Result<Vec<FileCopy>, FileError> {
        let mut copies = Vec::new();
        let mut folders = Vec::new();
        let created: HashMap<String, String> = lock(&self.placements)
            .iter()
            .filter(|(_, placed)| placed.created)
            .map(|(source, placed)| (source.clone(), placed.name.clone()))
            .collect();
        let mut used: HashSet<_> = created.values().map(|name| self.key(name)).collect();
        for source in &request.sources {
            self.check()?;
            let entry = match self.from.stat(source).await {
                Ok(entry) => entry,
                Err(error) => {
                    self.tolerate(source, error)?;
                    continue;
                }
            };
            let before = created.get(source).cloned();
            let ours = before.is_some();
            let mut name = before.unwrap_or_else(|| self.free_name(base_name(source), &mut used));
            let mut to = self.to.join(&request.folder, &name);
            if !ours && exists(self.to.as_ref(), &to).await? {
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
            let placed = Placed {
                name,
                created: ours,
            };
            lock(&self.placements).insert(source.clone(), placed);
            match entry.kind {
                EntryKind::Folder => folders.push(FolderCopy::new(source.clone(), to, None)),
                EntryKind::File => self.add(&mut copies, source.clone(), to, entry, None),
                EntryKind::Other => self.update(|s| s.skipped += 1),
            }
        }
        self.look_inside(&mut folders, &mut copies).await?;
        self.create_folders(&mut folders).await?;
        // O que está em uma pasta que não pôde ser criada conta só como a falha dela.
        copies.retain(|copy: &FileCopy| {
            let ready = copy.folder.is_none_or(|at| folders[at].ready);
            if !ready {
                self.update(|s| {
                    s.total_files -= 1;
                    s.total_bytes -= copy.entry.size;
                });
            }
            ready
        });
        Ok(copies)
    }

    /// Lista tudo o que há nas pastas antes de criar algo no destino. Se ele estiver dentro da origem,
    /// por um caminho que não se reconhece, o que é criado não entra na lista, que não teria fim.
    async fn look_inside(
        &self,
        folders: &mut Vec<FolderCopy>,
        copies: &mut Vec<FileCopy>,
    ) -> Result<(), FileError> {
        let mut at = 0;
        while at < folders.len() {
            self.check()?;
            let (from, to) = (folders[at].from.clone(), folders[at].to.clone());
            let entries = match self.from.list(&from).await {
                Ok(entries) => entries,
                Err(error) => {
                    self.tolerate(&from, error)?;
                    folders[at].ready = false;
                    at += 1;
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
                    EntryKind::Folder => folders.push(FolderCopy::new(source, target, Some(at))),
                    EntryKind::File => self.add(copies, source, target, entry, Some(at)),
                    EntryKind::Other => self.update(|s| s.skipped += 1),
                }
            }
            at += 1;
        }
        Ok(())
    }

    /// As de dentro vêm sempre depois da que as contém.
    async fn create_folders(&self, folders: &mut [FolderCopy]) -> Result<(), FileError> {
        for at in 0..folders.len() {
            self.check()?;
            let parent_ready = folders[at]
                .parent
                .is_none_or(|parent| folders[parent].ready);
            folders[at].ready &= parent_ready;
            if !folders[at].ready {
                continue;
            }
            let FolderCopy { from, to, .. } = &folders[at];
            if let Err(error) = self.create_folder(from, to).await {
                self.tolerate(from, error)?;
                folders[at].ready = false;
            }
        }
        Ok(())
    }

    async fn create_folder(&self, from: &str, to: &str) -> Result<(), FileError> {
        let created = self.to.create_folder(to).await;
        // Na queda, a resposta pode ter se perdido depois de a pasta ser criada.
        if matches!(created, Ok(()) | Err(FileError::Closed)) {
            self.created(from);
        }
        match created {
            Ok(()) => Ok(()),
            // Já existir só é um problema se não for uma pasta.
            Err(error) => match self.to.stat(to).await {
                Ok(existing) if existing.kind == EntryKind::Folder => Ok(()),
                Ok(_) => Err(FileError::AlreadyExists),
                Err(_) => Err(error),
            },
        }
    }

    fn add(
        &self,
        copies: &mut Vec<FileCopy>,
        from: String,
        to: String,
        entry: Entry,
        folder: Option<usize>,
    ) {
        self.update(|s| {
            s.total_files += 1;
            s.total_bytes += entry.size;
        });
        copies.push(FileCopy {
            from,
            to,
            entry,
            folder,
        });
    }

    fn created(&self, source: &str) {
        if let Some(placed) = lock(&self.placements).get_mut(source) {
            placed.created = true;
        }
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
        let downloaded = lock(&self.status).to.is_none();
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
                self.created(&copy.from);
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
