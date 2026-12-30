//! Busca de arquivos e pastas pelo nome, da pasta aberta para baixo.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshm_domain::files::Entry;
use sshm_domain::name_query::NameQuery;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::files::{Files, FilesError, PARALLEL, is_real_folder};
use crate::lock;
use crate::ports::{FileError, FileSystem, SearchSink};
use crate::terminal_sessions::SessionId;

/// Mais que isto ninguém lê; vale refinar a busca.
const MAX_FOUND: usize = 1000;
const REPORT_EVERY: Duration = Duration::from_millis(150);
/// Pastas do próprio Linux, sem arquivos de verdade e quase sem fim.
const VIRTUAL: [&str; 3] = ["/proc", "/sys", "/dev"];

pub type SearchId = u64;

#[derive(Debug, Clone)]
pub struct SearchRequest {
    /// `None` busca neste computador.
    pub place: Option<SessionId>,
    pub folder: String,
    pub query: NameQuery,
    /// Entra também em pastas ocultas.
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Pasta em que está.
    pub folder: String,
    pub entry: Entry,
}

/// Quanto já foi visto.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub folders: usize,
    /// Pastas que não puderam ser lidas, em geral por falta de permissão.
    pub unread: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchEnd {
    Complete,
    /// Há mais resultados do que os entregues.
    Limited,
    Cancelled,
    Failed(FileError),
}

pub struct Searches {
    files: Arc<Files>,
    next_id: AtomicU64,
    running: Arc<Mutex<HashMap<SearchId, watch::Sender<bool>>>>,
}

impl Searches {
    pub fn new(files: Arc<Files>) -> Self {
        Self {
            files,
            next_id: AtomicU64::new(1),
            running: Arc::default(),
        }
    }

    /// Começa a buscar. Os resultados chegam aos poucos em `sink`.
    pub async fn start(
        &self,
        request: SearchRequest,
        sink: Arc<dyn SearchSink>,
    ) -> Result<SearchId, FilesError> {
        let files = self.files.at(request.place).await?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (cancel, mut cancelled) = watch::channel(false);
        lock(&self.running).insert(id, cancel);
        let running = Arc::clone(&self.running);
        tokio::spawn(async move {
            let mut walk = Walk {
                files,
                sink,
                found: Vec::new(),
                total: 0,
                seen: Seen::default(),
            };
            let end = tokio::select! {
                end = walk.run(request) => end,
                _ = cancelled.wait_for(|c| *c) => SearchEnd::Cancelled,
            };
            lock(&running).remove(&id);
            if let SearchEnd::Failed(error) = &end {
                log::warn!("busca: {}", error.summary());
            }
            walk.report();
            walk.sink.ended(end);
        });
        Ok(id)
    }

    pub fn cancel(&self, id: SearchId) {
        if let Some(cancel) = lock(&self.running).get(&id) {
            cancel.send_replace(true);
        }
    }

    pub fn cancel_all(&self) {
        for cancel in lock(&self.running).values() {
            cancel.send_replace(true);
        }
    }
}

struct Walk {
    files: Arc<dyn FileSystem>,
    sink: Arc<dyn SearchSink>,
    /// Achados ainda não entregues.
    found: Vec<Found>,
    total: usize,
    seen: Seen,
}

impl Walk {
    fn report(&mut self) {
        self.sink.found(std::mem::take(&mut self.found), self.seen);
    }

    /// Vai das pastas mais próximas para as mais fundas, sem seguir links, que poderiam dar
    /// voltas sem fim.
    async fn run(&mut self, request: SearchRequest) -> SearchEnd {
        let SearchRequest {
            folder,
            query,
            hidden,
            ..
        } = request;
        let mut waiting = VecDeque::from([folder]);
        let mut reading = JoinSet::new();
        let mut ticks = tokio::time::interval(REPORT_EVERY);
        loop {
            while reading.len() < PARALLEL
                && let Some(folder) = waiting.pop_front()
            {
                let files = Arc::clone(&self.files);
                reading.spawn(async move {
                    let entries = files.list(&folder).await;
                    (folder, entries)
                });
            }
            let (folder, entries) = tokio::select! {
                read = reading.join_next() => match read {
                    Some(Ok(read)) => read,
                    Some(Err(error)) => std::panic::resume_unwind(error.into_panic()),
                    None => return SearchEnd::Complete,
                },
                _ = ticks.tick() => {
                    self.report();
                    continue;
                }
            };
            self.seen.folders += 1;
            let entries = match entries {
                Ok(entries) => entries,
                // Sem a conexão, nenhuma outra pasta poderia ser lida.
                Err(FileError::Closed) => return SearchEnd::Failed(FileError::Closed),
                Err(_) => {
                    self.seen.unread += 1;
                    continue;
                }
            };
            for entry in entries.into_iter().filter(|e| hidden || !e.hidden) {
                if is_real_folder(&entry) {
                    let path = self.files.join(&folder, &entry.name);
                    if !VIRTUAL.contains(&path.as_str()) {
                        waiting.push_back(path);
                    }
                }
                if query.matches(&entry.name) {
                    if self.total == MAX_FOUND {
                        return SearchEnd::Limited;
                    }
                    self.total += 1;
                    self.found.push(Found {
                        folder: folder.clone(),
                        entry,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "searches_tests.rs"]
mod tests;
