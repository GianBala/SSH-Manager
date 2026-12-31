//! Navegação e manuseio de arquivos, deste computador e dos servidores com sessão aberta.

use std::future::Future;
use std::sync::Arc;

use sshm_domain::files::{Entry, EntryKind, FileNameError, check_name};
use sshm_domain::host::HostId;
use thiserror::Error;
use tokio::task::JoinSet;

use crate::connections::OpenError;
use crate::ports::{FileError, FileSystem, SessionClosed};
use crate::terminal_sessions::{SessionId, TerminalSessions};

/// Operações simultâneas em uma conexão. Compensa a latência sem afogar o servidor.
pub(crate) const PARALLEL: usize = 8;

#[derive(Debug, Error)]
pub enum FilesError {
    #[error(transparent)]
    Session(#[from] SessionClosed),
    /// A conexão própria para arquivos, usada quando o servidor só aceita um canal, falhou.
    #[error(transparent)]
    Open(#[from] OpenError),
    #[error(transparent)]
    Name(#[from] FileNameError),
    #[error("“{name}”: {error}")]
    File { name: String, error: FileError },
    #[error("a pasta não pode ir para dentro dela mesma")]
    IntoItself,
    #[error("a origem e o destino são a mesma pasta")]
    SamePlace,
    #[error("esta transferência não pode mais ser repetida")]
    CannotRetry,
}

/// Junta ao erro o nome do arquivo, sem o caminho.
pub(crate) fn about(path: &str) -> impl FnOnce(FileError) -> FilesError {
    let name = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(path)
        .to_owned();
    move |error| FilesError::File { name, error }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<Entry>,
}

pub struct Files {
    sessions: Arc<TerminalSessions>,
    local: Arc<dyn FileSystem>,
}

impl Files {
    pub fn new(sessions: Arc<TerminalSessions>, local: Arc<dyn FileSystem>) -> Self {
        Self { sessions, local }
    }

    pub(crate) fn local(&self) -> Arc<dyn FileSystem> {
        Arc::clone(&self.local)
    }

    /// `None` é este computador.
    pub(crate) fn host(&self, place: Option<SessionId>) -> Result<Option<HostId>, FilesError> {
        Ok(place.map(|s| self.sessions.host(s)).transpose()?)
    }

    /// Se os dois lugares são o mesmo computador, até onde dá para saber.
    pub(crate) fn same(
        &self,
        one: Option<SessionId>,
        other: Option<SessionId>,
    ) -> Result<bool, FilesError> {
        let place = |p: Option<SessionId>| p.map(|s| self.sessions.place(s)).transpose();
        Ok(place(one)? == place(other)?)
    }

    /// Arquivos do servidor de uma sessão ou, sem sessão, deste computador.
    pub(crate) async fn at(
        &self,
        place: Option<SessionId>,
    ) -> Result<Arc<dyn FileSystem>, FilesError> {
        match place {
            None => Ok(self.local()),
            Some(session) => self.sessions.files(session).await,
        }
    }

    /// Lista uma pasta. Sem caminho, começa pela pasta pessoal.
    pub async fn list(
        &self,
        place: Option<SessionId>,
        path: Option<&str>,
    ) -> Result<Listing, FilesError> {
        let files = self.at(place).await?;
        match list(files.as_ref(), path).await {
            // O canal de arquivos pode cair sozinho, com a sessão de pé; vale abrir outro.
            Err(FilesError::File {
                error: FileError::Closed,
                ..
            }) if place.is_some() => {
                self.sessions.reset_files(place.unwrap_or_default()).await;
                list(self.at(place).await?.as_ref(), path).await
            }
            result => result,
        }
    }

    /// Abre a pasta com que o usuário quer começar. Se ela não abrir, porque foi apagada, por exemplo,
    /// abre a pessoal, e o segundo valor é `true`.
    pub async fn start(
        &self,
        session: SessionId,
        folder: &str,
    ) -> Result<(Listing, bool), FilesError> {
        if folder.is_empty() {
            return Ok((self.list(Some(session), None).await?, false));
        }
        match self.list(Some(session), Some(folder)).await {
            Ok(listing) => Ok((listing, false)),
            Err(FilesError::File { error, .. }) if !matches!(error, FileError::Closed) => {
                Ok((self.list(Some(session), None).await?, true))
            }
            Err(error) => Err(error),
        }
    }

    pub async fn create_folder(
        &self,
        session: SessionId,
        folder: &str,
        name: &str,
    ) -> Result<(), FilesError> {
        check_name(name)?;
        let files = self.at(Some(session)).await?;
        let path = files.join(folder, name);
        files.create_folder(&path).await.map_err(about(&path))
    }

    pub async fn rename(
        &self,
        session: SessionId,
        path: &str,
        name: &str,
    ) -> Result<(), FilesError> {
        check_name(name)?;
        let files = self.at(Some(session)).await?;
        let Some(folder) = files.parent(path) else {
            return Err(about(path)(FileError::Denied));
        };
        let to = files.join(&folder, name);
        files.rename(path, &to).await.map_err(about(&to))
    }

    /// Leva para outra pasta do mesmo servidor.
    pub async fn move_to(
        &self,
        session: SessionId,
        paths: &[String],
        folder: &str,
    ) -> Result<(), FilesError> {
        let files = self.at(Some(session)).await?;
        for path in paths {
            if folder == path || folder.starts_with(&format!("{path}/")) {
                return Err(FilesError::IntoItself);
            }
            let Some(name) = path.rsplit('/').next().filter(|n| !n.is_empty()) else {
                return Err(about(path)(FileError::Denied));
            };
            let to = files.join(folder, name);
            files.rename(path, &to).await.map_err(about(&to))?;
        }
        Ok(())
    }

    /// Exclui de vez, com tudo o que houver dentro das pastas. Links são excluídos, mas não
    /// o que está do outro lado deles.
    pub async fn delete(&self, session: SessionId, paths: &[String]) -> Result<(), FilesError> {
        let files = self.at(Some(session)).await?;
        let mut folders = Vec::new();
        let mut others = Vec::new();
        for path in paths {
            let entry = files.inspect(path).await.map_err(about(path))?;
            if is_real_folder(&entry) {
                folders.push(path.clone());
            } else {
                others.push(path.clone());
            }
        }
        let (inner_folders, inner_others) = walk(&files, &folders).await?;
        others.extend(inner_others.into_iter().map(|(path, _)| path));
        each(others, |path| {
            let files = Arc::clone(&files);
            async move { files.remove_file(&path).await.map_err(about(&path)) }
        })
        .await?;
        // As pastas de dentro vêm depois das que as contêm.
        for path in inner_folders.iter().rev() {
            files.remove_folder(path).await.map_err(about(path))?;
        }
        Ok(())
    }

    /// Troca as permissões e, com `inside`, também as de tudo o que está dentro das pastas.
    /// Arquivos não ganham permissão de execução só porque a pasta a tem.
    pub async fn set_mode(
        &self,
        session: SessionId,
        paths: &[String],
        mode: u32,
        inside: bool,
    ) -> Result<(), FilesError> {
        let files = self.at(Some(session)).await?;
        let mut changes = Vec::new();
        for path in paths {
            let entry = files.inspect(path).await.map_err(about(path))?;
            if inside && is_real_folder(&entry) {
                let (folders, others) = walk(&files, std::slice::from_ref(path)).await?;
                // Antes de percorrer, para não perder o acesso no meio do caminho, a lista
                // já está pronta; e as pastas mudam por último, de dentro para fora.
                for (path, entry) in others {
                    if !entry.link {
                        let executable = entry.mode.unwrap_or(0) & 0o111;
                        changes.push((path, (mode & !0o111) | (mode & executable)));
                    }
                }
                each(std::mem::take(&mut changes), |(path, mode)| {
                    let files = Arc::clone(&files);
                    async move { files.set_mode(&path, mode).await.map_err(about(&path)) }
                })
                .await?;
                for path in folders.iter().rev() {
                    files.set_mode(path, mode).await.map_err(about(path))?;
                }
            } else {
                files.set_mode(path, mode).await.map_err(about(path))?;
            }
        }
        Ok(())
    }
}

async fn list(files: &dyn FileSystem, path: Option<&str>) -> Result<Listing, FilesError> {
    let wanted = path.unwrap_or("~");
    // O caminho inteiro, porque o erro pode estar em qualquer parte do que o usuário digitou.
    let failed = |name: &str, error| FilesError::File {
        name: name.to_owned(),
        error,
    };
    let path = files.resolve(wanted).await.map_err(|e| failed(wanted, e))?;
    let entries = files.list(&path).await.map_err(|e| failed(&path, e))?;
    Ok(Listing {
        parent: files.parent(&path),
        path,
        entries,
    })
}

pub(crate) fn is_real_folder(entry: &Entry) -> bool {
    entry.kind == EntryKind::Folder && !entry.link
}

/// Percorre pastas sem seguir links. As pastas de dentro vêm sempre depois da que as contém.
async fn walk(
    files: &Arc<dyn FileSystem>,
    roots: &[String],
) -> Result<(Vec<String>, Vec<(String, Entry)>), FilesError> {
    let mut folders = Vec::new();
    let mut others = Vec::new();
    let mut level = roots.to_vec();
    while !level.is_empty() {
        folders.extend(level.iter().cloned());
        let listed = each(level, |path| {
            let files = Arc::clone(files);
            async move {
                let entries = files.list(&path).await.map_err(about(&path))?;
                Ok::<_, FilesError>((path, entries))
            }
        })
        .await?;
        level = Vec::new();
        for (folder, entries) in listed {
            for entry in entries {
                let path = files.join(&folder, &entry.name);
                if is_real_folder(&entry) {
                    level.push(path);
                } else {
                    others.push((path, entry));
                }
            }
        }
    }
    Ok((folders, others))
}

/// Aplica `work` a cada item, com algumas execuções ao mesmo tempo, e para no primeiro erro.
async fn each<T, R, F, W>(
    items: impl IntoIterator<Item = T>,
    mut work: W,
) -> Result<Vec<R>, FilesError>
where
    R: Send + 'static,
    F: Future<Output = Result<R, FilesError>> + Send + 'static,
    W: FnMut(T) -> F,
{
    let mut running = JoinSet::new();
    let mut results = Vec::new();
    for item in items {
        if running.len() >= PARALLEL {
            results.push(joined(running.join_next().await)?);
        }
        running.spawn(work(item));
    }
    while !running.is_empty() {
        results.push(joined(running.join_next().await)?);
    }
    Ok(results)
}

fn joined<R>(
    result: Option<Result<Result<R, FilesError>, tokio::task::JoinError>>,
) -> Result<R, FilesError> {
    match result {
        Some(Ok(result)) => result,
        // Só acontece se a tarefa entrou em pânico, já que nenhuma é cancelada antes daqui.
        Some(Err(error)) => std::panic::resume_unwind(error.into_panic()),
        None => Err(FilesError::Session(SessionClosed)),
    }
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
