//! Arquivos do servidor, pelo protocolo SFTP.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use data_encoding::HEXLOWER;
use russh_sftp::client::error::Error;
use russh_sftp::client::fs::File;
use russh_sftp::client::{Config, SftpSession};
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags, StatusCode};
use sshm_application::ports::{Attributes, FileError, FileReader, FileSystem, FileWriter};
use sshm_domain::files::{Entry, EntryKind, check_name, join, normalize, parent};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::task::JoinSet;

/// Um disco lento ou uma pasta enorme demoram, mas não para sempre.
const REPLY_TIMEOUT: u64 = 60;
const READ_SIZE: usize = 256 * 1024;

/// Arquivos temporários que ficaram em um servidor porque a conexão caiu antes de apagá-los. São
/// apagados na próxima vez que os arquivos dele forem abertos, e só eles: nunca pelo nome.
#[derive(Clone, Default)]
pub struct Leftovers(Arc<Mutex<Vec<String>>>);

impl Leftovers {
    fn add(&self, path: String) {
        let mut paths = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        paths.push(path);
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Um arquivo temporário no servidor. Se não for resolvido, entra nas sobras.
struct Temporary {
    path: String,
    leftovers: Leftovers,
}

impl Temporary {
    /// Não existe mais com este nome.
    fn gone(mut self) {
        self.path.clear();
    }

    async fn remove(self, session: &SftpSession) {
        let removed = session.remove_file(self.path.as_str()).await;
        if matches!(removed.map_err(failed), Ok(()) | Err(FileError::NotFound)) {
            self.gone();
        }
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if !self.path.is_empty() {
            self.leftovers.add(std::mem::take(&mut self.path));
        }
    }
}

pub struct Sftp {
    session: Arc<SftpSession>,
    home: String,
    leftovers: Leftovers,
}

impl Sftp {
    pub async fn new(
        stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
        leftovers: Leftovers,
    ) -> Result<Self, FileError> {
        let config = Config {
            request_timeout_secs: REPLY_TIMEOUT,
            ..Config::default()
        };
        let session = SftpSession::new_with_config(stream, config)
            .await
            .map_err(failed)?;
        let home = session.canonicalize(".").await.map_err(failed)?;
        let files = Self {
            session: Arc::new(session),
            home: home.to_string(),
            leftovers,
        };
        for path in files.leftovers.take() {
            let (old, session) = (files.temporary(path), Arc::clone(&files.session));
            tokio::spawn(async move { old.remove(&session).await });
        }
        Ok(files)
    }

    fn temporary(&self, path: String) -> Temporary {
        Temporary {
            path,
            leftovers: self.leftovers.clone(),
        }
    }

    async fn create_temporary(&self, target: &str) -> Result<(Temporary, File), FileError> {
        let folder = parent(target).unwrap_or_else(|| "/".into());
        let mut random = [0; 6];
        getrandom::fill(&mut random).map_err(|e| FileError::Other(e.to_string()))?;
        let name = format!(".ssh-manager-{}.parte", HEXLOWER.encode(&random));
        let temporary = self.temporary(join(&folder, &name));
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let opened = self.session.open_with_flags(temporary.path.as_str(), flags);
        match opened.await {
            Ok(file) => Ok((temporary, file)),
            Err(error) => {
                // Sem uma resposta do servidor, o arquivo pode ter sido criado.
                if matches!(error, Error::Status(_)) {
                    temporary.gone();
                }
                Err(failed(error))
            }
        }
    }
}

fn failed(error: Error) -> FileError {
    match error {
        Error::Status(status) => match status.status_code {
            StatusCode::NoSuchFile => FileError::NotFound,
            StatusCode::PermissionDenied => FileError::Denied,
            StatusCode::NoConnection | StatusCode::ConnectionLost => FileError::Closed,
            // O protocolo não diz o motivo das outras falhas.
            StatusCode::Failure => FileError::Other("o servidor recusou a operação".into()),
            _ => FileError::Other(status.error_message),
        },
        Error::Timeout => FileError::Other("o servidor demorou demais para responder".into()),
        Error::IO(_) | Error::UnexpectedBehavior(_) => FileError::Closed,
        error => FileError::Other(error.to_string()),
    }
}

/// Erros de leitura e escrita chegam embrulhados em `io::Error`.
fn io_failed(error: std::io::Error) -> FileError {
    match error.downcast::<Error>() {
        Ok(error) => failed(error),
        Err(error) if error.to_string().is_empty() => {
            FileError::Other("o servidor recusou a operação".into())
        }
        Err(error) => match error.kind() {
            std::io::ErrorKind::NotFound => FileError::NotFound,
            std::io::ErrorKind::PermissionDenied => FileError::Denied,
            std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::ConnectionReset => FileError::Closed,
            _ => FileError::Other(match error.to_string().as_str() {
                "Failure" => "o servidor recusou a operação; o disco pode estar cheio".into(),
                other => other.to_owned(),
            }),
        },
    }
}

fn kind(attributes: &FileAttributes) -> EntryKind {
    match attributes.file_type() {
        FileType::Dir => EntryKind::Folder,
        FileType::File => EntryKind::File,
        _ => EntryKind::Other,
    }
}

fn entry(name: String, attributes: &FileAttributes) -> Entry {
    Entry {
        hidden: name.starts_with('.'),
        name,
        kind: kind(attributes),
        link: attributes.is_symlink(),
        size: attributes.size.unwrap_or(0),
        modified: attributes.mtime.map(|t| u64::from(t) * 1000),
        mode: attributes.permissions.map(|p| p & 0o7777),
    }
}

fn name_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or_default().to_owned()
}

#[async_trait]
impl FileSystem for Sftp {
    async fn resolve(&self, path: &str) -> Result<String, FileError> {
        Ok(match path.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                normalize(&join(&self.home, rest))
            }
            _ if path.starts_with('/') => normalize(path),
            _ => normalize(&join(&self.home, path)),
        })
    }

    async fn list(&self, path: &str) -> Result<Vec<Entry>, FileError> {
        let listed = self.session.read_dir(path).await.map_err(failed)?;
        let mut entries = Vec::new();
        let mut links = JoinSet::new();
        for item in listed {
            let name = item.file_name().to_string();
            // Um servidor mal-intencionado poderia mandar nomes como `../../x`.
            if check_name(&name).is_err() {
                continue;
            }
            let link = entry(name, &item.metadata());
            if link.link {
                let (session, target) = (Arc::clone(&self.session), join(path, &link.name));
                links.spawn(async move {
                    let target = session.metadata(target.as_str()).await;
                    follow(link, target.ok().as_ref())
                });
            } else {
                entries.push(link);
            }
        }
        while let Some(link) = links.join_next().await {
            entries.extend(link);
        }
        Ok(entries)
    }

    async fn stat(&self, path: &str) -> Result<Entry, FileError> {
        let attributes = self.session.metadata(path).await.map_err(failed)?;
        Ok(entry(name_of(path), &attributes))
    }

    async fn inspect(&self, path: &str) -> Result<Entry, FileError> {
        let attributes = self.session.symlink_metadata(path).await.map_err(failed)?;
        Ok(entry(name_of(path), &attributes))
    }

    async fn create_folder(&self, path: &str) -> Result<(), FileError> {
        let created = self.session.create_dir(path).await.map_err(failed);
        unless_exists(created, self.inspect(path)).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), FileError> {
        // O servidor deveria recusar um destino ocupado, mas alguns o substituem.
        if from != to && self.inspect(to).await.is_ok() {
            return Err(FileError::AlreadyExists);
        }
        self.session.rename(from, to).await.map_err(failed)
    }

    async fn remove_file(&self, path: &str) -> Result<(), FileError> {
        self.session.remove_file(path).await.map_err(failed)
    }

    async fn remove_folder(&self, path: &str) -> Result<(), FileError> {
        self.session.remove_dir(path).await.map_err(failed)
    }

    async fn set_mode(&self, path: &str, mode: u32) -> Result<(), FileError> {
        let attributes = FileAttributes {
            permissions: Some(mode & 0o7777),
            ..FileAttributes::empty()
        };
        self.session
            .set_metadata(path, attributes)
            .await
            .map_err(failed)
    }

    async fn read(&self, path: &str) -> Result<Box<dyn FileReader>, FileError> {
        let file = self.session.open(path).await.map_err(failed)?;
        Ok(Box::new(Reader(file)))
    }

    /// Grava em um arquivo ao lado e troca no fim, para uma queda no meio não estragar o que
    /// já existia. Se não der para manter o dono e as permissões assim, grava direto.
    async fn write(
        &self,
        path: &str,
        attributes: &Attributes,
    ) -> Result<Box<dyn FileWriter>, FileError> {
        let existing = match self.session.metadata(path).await.map_err(failed) {
            Ok(existing) => Some(existing),
            Err(FileError::NotFound) => None,
            Err(error) => return Err(error),
        };
        if existing.as_ref().is_some_and(|e| e.is_dir()) {
            return Err(FileError::AlreadyExists);
        }
        // Em um link, o que muda é o arquivo para onde ele aponta.
        let target = match &existing {
            Some(_) => {
                let real = self.session.canonicalize(path).await.map_err(failed)?;
                real.to_string()
            }
            None => path.to_owned(),
        };
        let writer = |file, temporary| {
            Box::new(Writer {
                session: Arc::clone(&self.session),
                file,
                target: target.clone(),
                temporary,
                replaces: existing.is_some(),
                modified: attributes.modified,
            })
        };
        let wanted = match &existing {
            Some(e) => FileAttributes {
                uid: e.uid,
                gid: e.gid,
                permissions: e.permissions.map(|p| p & 0o7777),
                ..FileAttributes::empty()
            },
            None => FileAttributes {
                permissions: attributes.mode.map(|m| m & 0o777),
                ..FileAttributes::empty()
            },
        };
        match self.create_temporary(&target).await {
            Ok((temporary, file)) => {
                let kept = wanted.is_unset() || file.set_metadata(wanted).await.is_ok();
                // Em um arquivo novo, as permissões do servidor servem.
                if kept || existing.is_none() {
                    return Ok(writer(file, Some(temporary)));
                }
                drop(file);
                temporary.remove(&self.session).await;
            }
            Err(FileError::Closed) => return Err(FileError::Closed),
            Err(error) if existing.is_none() => return Err(error),
            Err(_) => {}
        }
        let flags = OpenFlags::WRITE | OpenFlags::TRUNCATE;
        let file = self
            .session
            .open_with_flags(target.as_str(), flags)
            .await
            .map_err(failed)?;
        Ok(writer(file, None))
    }

    fn join(&self, folder: &str, name: &str) -> String {
        join(folder, name)
    }

    fn parent(&self, path: &str) -> Option<String> {
        parent(path)
    }

    fn adapt_name(&self, name: &str) -> String {
        name.replace('/', "_")
    }

    fn ignores_case(&self) -> bool {
        false
    }
}

trait IsUnset {
    fn is_unset(&self) -> bool;
}

impl IsUnset for FileAttributes {
    fn is_unset(&self) -> bool {
        self.uid.is_none() && self.gid.is_none() && self.permissions.is_none()
    }
}

/// O tipo e o tamanho mostrados são os do destino do link.
fn follow(link: Entry, target: Option<&FileAttributes>) -> Entry {
    match target {
        Some(target) => Entry {
            kind: kind(target),
            size: target.size.unwrap_or(0),
            mode: target.permissions.map(|p| p & 0o7777),
            ..link
        },
        None => Entry {
            kind: EntryKind::Other,
            ..link
        },
    }
}

/// O SFTP responde só "falhou" quando o nome está ocupado.
async fn unless_exists(
    result: Result<(), FileError>,
    existing: impl Future<Output = Result<Entry, FileError>>,
) -> Result<(), FileError> {
    match result {
        Err(FileError::Other(_)) if existing.await.is_ok() => Err(FileError::AlreadyExists),
        result => result,
    }
}

struct Reader(File);

#[async_trait]
impl FileReader for Reader {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, FileError> {
        let mut data = Vec::with_capacity(READ_SIZE);
        let read = self.0.read_buf(&mut data).await.map_err(io_failed)?;
        Ok((read > 0).then_some(data))
    }
}

struct Writer {
    session: Arc<SftpSession>,
    file: File,
    target: String,
    /// `None` quando a gravação é direto no arquivo.
    temporary: Option<Temporary>,
    replaces: bool,
    modified: Option<u64>,
}

impl Writer {
    async fn put_in_place(&self, temporary: &str) -> Result<(), FileError> {
        let (session, target) = (&self.session, self.target.as_str());
        if session
            .posix_rename(temporary, target)
            .await
            .map_err(failed)?
        {
            return Ok(());
        }
        if !self.replaces {
            return session.rename(temporary, target).await.map_err(failed);
        }
        // Sem a troca direta, o original muda de nome e só é apagado com o novo no lugar.
        let reserve = temporary.replace(".parte", ".anterior");
        session
            .rename(target, reserve.as_str())
            .await
            .map_err(failed)?;
        let Err(error) = session.rename(temporary, target).await else {
            let _ = session.remove_file(reserve.as_str()).await;
            return Ok(());
        };
        match session.rename(reserve.as_str(), target).await {
            Ok(()) => Err(failed(error)),
            Err(_) => Err(FileError::Other(format!(
                "a troca parou no meio, e o arquivo anterior ficou em “{reserve}”"
            ))),
        }
    }
}

#[async_trait]
impl FileWriter for Writer {
    async fn write(&mut self, data: &[u8]) -> Result<(), FileError> {
        self.file.write_all(data).await.map_err(io_failed)
    }

    async fn finish(mut self: Box<Self>) -> Result<(), FileError> {
        let closed = self.file.shutdown().await.map_err(io_failed);
        let temporary = self.temporary.take();
        let written = temporary.as_ref().map_or(&self.target, |t| &t.path);
        if let Some(modified) = self.modified.and_then(|m| u32::try_from(m / 1000).ok()) {
            let times = FileAttributes {
                atime: Some(modified),
                mtime: Some(modified),
                ..FileAttributes::empty()
            };
            // Perder a data não justifica perder a cópia.
            let _ = self.session.set_metadata(written.as_str(), times).await;
        }
        let Some(temporary) = temporary else {
            return closed;
        };
        let placed = match closed {
            Ok(()) => self.put_in_place(&temporary.path).await,
            Err(error) => Err(error),
        };
        match placed {
            Ok(()) => temporary.gone(),
            Err(_) => temporary.remove(&self.session).await,
        }
        placed
    }

    async fn discard(self: Box<Self>) {
        let Self {
            session,
            file,
            temporary,
            ..
        } = *self;
        drop(file);
        if let Some(temporary) = temporary {
            temporary.remove(&session).await;
        }
    }
}

#[cfg(test)]
#[path = "sftp_tests.rs"]
mod tests;
