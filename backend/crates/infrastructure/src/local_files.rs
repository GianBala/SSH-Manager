//! Arquivos deste computador.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use async_trait::async_trait;
use sshm_application::ports::{Attributes, FileError, FileReader, FileSystem, FileWriter};
use sshm_domain::files::{Entry, EntryKind};
use tempfile::TempPath;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const READ_SIZE: usize = 256 * 1024;
/// No Windows, a pasta acima das unidades de disco.
const DRIVES: &str = "";

pub struct LocalFiles {
    home: PathBuf,
}

impl LocalFiles {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }
}

fn failed(error: io::Error) -> FileError {
    match error.kind() {
        io::ErrorKind::NotFound => FileError::NotFound,
        io::ErrorKind::PermissionDenied => FileError::Denied,
        io::ErrorKind::AlreadyExists => FileError::AlreadyExists,
        io::ErrorKind::StorageFull => FileError::Other("o disco está cheio".into()),
        io::ErrorKind::DirectoryNotEmpty => FileError::Other("a pasta não está vazia".into()),
        _ => FileError::Other(error.to_string()),
    }
}

/// Operações de disco podem demorar, como em uma unidade de rede.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, FileError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result.map_err(failed),
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

#[cfg(windows)]
fn is_hidden(_name: &str, metadata: Option<&std::fs::Metadata>) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    metadata.is_some_and(|m| m.file_attributes() & HIDDEN != 0)
}

#[cfg(unix)]
fn is_hidden(name: &str, _metadata: Option<&std::fs::Metadata>) -> bool {
    name.starts_with('.')
}

#[cfg(windows)]
fn mode(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}

#[cfg(unix)]
fn mode(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode() & 0o7777)
}

/// `own` descreve o próprio item; `target`, o destino, se ele for um link.
fn entry(name: String, own: &std::fs::Metadata, target: Option<&std::fs::Metadata>) -> Entry {
    let kind = match target {
        Some(m) if m.is_dir() => EntryKind::Folder,
        Some(m) if m.is_file() => EntryKind::File,
        _ => EntryKind::Other,
    };
    let shown = target.unwrap_or(own);
    let modified = shown
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    Entry {
        hidden: is_hidden(&name, Some(own)),
        name,
        kind,
        link: own.is_symlink(),
        size: shown.len(),
        modified: modified.and_then(|d| u64::try_from(d.as_millis()).ok()),
        mode: mode(shown),
    }
}

fn read_entry(path: &Path) -> io::Result<Entry> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let own = std::fs::symlink_metadata(path)?;
    let target = if own.is_symlink() {
        std::fs::metadata(path).ok()
    } else {
        Some(own.clone())
    };
    Ok(entry(name, &own, target.as_ref()))
}

fn drives() -> Vec<Entry> {
    ('A'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| Path::new(root).exists())
        .map(|name| Entry {
            name,
            kind: EntryKind::Folder,
            link: false,
            size: 0,
            modified: None,
            mode: None,
            hidden: false,
        })
        .collect()
}

#[async_trait]
impl FileSystem for LocalFiles {
    async fn resolve(&self, path: &str) -> Result<String, FileError> {
        if cfg!(windows) && path == DRIVES {
            return Ok(DRIVES.into());
        }
        let wanted = match path.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                self.home.join(rest.trim_start_matches(['/', '\\']))
            }
            // `C:` sozinho seria a pasta atual da unidade, e não a raiz.
            _ if cfg!(windows) && path.ends_with(':') => PathBuf::from(format!("{path}\\")),
            _ => self.home.join(path),
        };
        #[cfg(windows)]
        let resolved = std::path::absolute(wanted).map_err(failed)?;
        #[cfg(unix)]
        let resolved = PathBuf::from(sshm_domain::files::normalize(&wanted.to_string_lossy()));
        Ok(resolved.to_string_lossy().into_owned())
    }

    async fn list(&self, path: &str) -> Result<Vec<Entry>, FileError> {
        let path = path.to_owned();
        blocking(move || {
            if cfg!(windows) && path == DRIVES {
                return Ok(drives());
            }
            let mut entries = Vec::new();
            for item in std::fs::read_dir(&path)? {
                // Um item que sumiu ou não pode ser lido não impede de ver os outros.
                if let Ok(entry) = item.and_then(|i| read_entry(&i.path())) {
                    entries.push(entry);
                }
            }
            Ok(entries)
        })
        .await
    }

    async fn stat(&self, path: &str) -> Result<Entry, FileError> {
        let path = PathBuf::from(path);
        blocking(move || {
            // Falha também quando o destino do link não existe.
            std::fs::metadata(&path)?;
            read_entry(&path)
        })
        .await
    }

    async fn inspect(&self, path: &str) -> Result<Entry, FileError> {
        let path = PathBuf::from(path);
        blocking(move || read_entry(&path)).await
    }

    async fn create_folder(&self, path: &str) -> Result<(), FileError> {
        let path = PathBuf::from(path);
        blocking(move || std::fs::create_dir(path)).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<(), FileError> {
        let (from, to) = (PathBuf::from(from), PathBuf::from(to));
        blocking(move || {
            if std::fs::symlink_metadata(&to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            std::fs::rename(from, to)
        })
        .await
    }

    async fn remove_file(&self, path: &str) -> Result<(), FileError> {
        let path = PathBuf::from(path);
        blocking(move || std::fs::remove_file(path)).await
    }

    async fn remove_folder(&self, path: &str) -> Result<(), FileError> {
        let path = PathBuf::from(path);
        blocking(move || std::fs::remove_dir(path)).await
    }

    #[cfg(unix)]
    async fn set_mode(&self, path: &str, mode: u32) -> Result<(), FileError> {
        use std::os::unix::fs::PermissionsExt;
        let path = PathBuf::from(path);
        let permissions = std::fs::Permissions::from_mode(mode & 0o7777);
        blocking(move || std::fs::set_permissions(path, permissions)).await
    }

    #[cfg(windows)]
    async fn set_mode(&self, _path: &str, _mode: u32) -> Result<(), FileError> {
        Err(FileError::Other(
            "o Windows não usa este tipo de permissão".into(),
        ))
    }

    async fn read(&self, path: &str) -> Result<Box<dyn FileReader>, FileError> {
        let file = tokio::fs::File::open(path).await.map_err(failed)?;
        Ok(Box::new(Reader(file)))
    }

    async fn write(
        &self,
        path: &str,
        attributes: &Attributes,
    ) -> Result<Box<dyn FileWriter>, FileError> {
        let (path, attributes) = (PathBuf::from(path), *attributes);
        let writer = blocking(move || Writer::create(path, attributes)).await?;
        Ok(Box::new(writer))
    }

    fn join(&self, folder: &str, name: &str) -> String {
        if folder.is_empty() {
            return name.to_owned();
        }
        Path::new(folder).join(name).to_string_lossy().into_owned()
    }

    fn parent(&self, path: &str) -> Option<String> {
        if path.is_empty() {
            return None;
        }
        match Path::new(path).parent() {
            Some(parent) => Some(parent.to_string_lossy().into_owned()),
            None => cfg!(windows).then(|| DRIVES.to_owned()),
        }
    }

    #[cfg(windows)]
    fn adapt_name(&self, name: &str) -> String {
        sshm_domain::files::windows_name(name)
    }

    #[cfg(unix)]
    fn adapt_name(&self, name: &str) -> String {
        name.replace('/', "_")
    }

    fn ignores_case(&self) -> bool {
        cfg!(windows)
    }
}

struct Reader(tokio::fs::File);

#[async_trait]
impl FileReader for Reader {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, FileError> {
        let mut data = Vec::with_capacity(READ_SIZE);
        let read = self.0.read_buf(&mut data).await.map_err(failed)?;
        Ok((read > 0).then_some(data))
    }
}

/// Grava ao lado do destino e troca no fim. O arquivo parcial some sozinho se for descartado.
struct Writer {
    file: tokio::fs::File,
    temporary: TempPath,
    target: PathBuf,
    modified: Option<u64>,
    downloaded: bool,
}

/// A marca que o Windows põe no que vem da internet. Com ela, o Office abre o documento no modo
/// protegido e o sistema avisa antes de executar um programa.
#[cfg(windows)]
fn mark_downloaded(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    // Um pendrive em FAT não guarda a marca, e isso não justifica perder a cópia.
    if let Err(error) = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        log::warn!("marca de arquivo baixado: {}", error.kind());
    }
}

#[cfg(unix)]
fn mark_downloaded(_path: &Path) {}

impl Writer {
    fn create(path: PathBuf, attributes: Attributes) -> io::Result<Self> {
        let existing = std::fs::metadata(&path).ok();
        if existing.as_ref().is_some_and(|m| m.is_dir()) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        // Em um link, o que muda é o arquivo para onde ele aponta.
        let target = if existing.is_some() {
            path.canonicalize()?
        } else {
            path
        };
        let folder = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut builder = tempfile::Builder::new();
        builder.prefix(".ssh-manager-").suffix(".parte");
        #[cfg(unix)]
        let new_file;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A máscara do sistema ainda retira o que o usuário não costuma liberar.
            let mode = attributes.mode.map_or(0o666, |m| m & 0o777);
            new_file = std::fs::Permissions::from_mode(mode);
            builder.permissions(new_file);
        }
        let temporary = builder.tempfile_in(folder)?;
        #[cfg(unix)]
        if let Some(existing) = &existing {
            temporary
                .as_file()
                .set_permissions(existing.permissions())?;
        }
        let (file, temporary) = temporary.into_parts();
        Ok(Self {
            file: tokio::fs::File::from_std(file),
            temporary,
            target,
            modified: attributes.modified,
            downloaded: attributes.downloaded,
        })
    }
}

#[async_trait]
impl FileWriter for Writer {
    async fn write(&mut self, data: &[u8]) -> Result<(), FileError> {
        self.file.write_all(data).await.map_err(failed)
    }

    async fn finish(mut self: Box<Self>) -> Result<(), FileError> {
        self.file.flush().await.map_err(failed)?;
        let Self {
            file,
            temporary,
            target,
            modified,
            downloaded,
        } = *self;
        let file = file.into_std().await;
        blocking(move || {
            // Antes da data, que a marca mudaria.
            if downloaded {
                mark_downloaded(&temporary);
            }
            if let Some(modified) = modified {
                // Perder a data não justifica perder a cópia.
                let _ = file.set_modified(UNIX_EPOCH + Duration::from_millis(modified));
            }
            // O Windows não troca um arquivo aberto.
            drop(file);
            temporary.persist(target).map_err(|e| e.error)
        })
        .await
    }

    async fn discard(self: Box<Self>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn put(files: &LocalFiles, path: &str, content: &[u8], attributes: Attributes) {
        let mut writer = files.write(path, &attributes).await.unwrap();
        writer.write(content).await.unwrap();
        writer.finish().await.unwrap();
    }

    #[tokio::test]
    async fn writes_only_when_complete() {
        let dir = tempfile::tempdir().unwrap();
        let files = LocalFiles::new(dir.path().to_path_buf());
        let path = files.resolve("~/notas.txt").await.unwrap();
        let attributes = Attributes {
            modified: Some(1_700_000_000_000),
            ..Attributes::default()
        };
        put(&files, &path, b"antes", attributes).await;
        assert_eq!(
            files.stat(&path).await.unwrap().modified,
            attributes.modified
        );

        let mut writer = files.write(&path, &Attributes::default()).await.unwrap();
        writer.write(b"pela metade").await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"antes");
        writer.discard().await;
        assert_eq!(std::fs::read(&path).unwrap(), b"antes");
        assert_eq!(files.list(&files.home()).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn folders_and_names() {
        let dir = tempfile::tempdir().unwrap();
        let files = LocalFiles::new(dir.path().to_path_buf());
        let folder = files.join(&files.home(), "pasta");
        files.create_folder(&folder).await.unwrap();
        assert_eq!(
            files.create_folder(&folder).await,
            Err(FileError::AlreadyExists)
        );
        assert_eq!(files.parent(&folder), Some(files.home()));
        assert_eq!(files.resolve("~/pasta/../pasta").await.unwrap(), folder);
        assert_eq!(files.stat("nao-existe").await, Err(FileError::NotFound));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn marks_only_what_came_from_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let files = LocalFiles::new(dir.path().to_path_buf());
        let mark = |path: &str| std::fs::read_to_string(format!("{path}:Zone.Identifier"));
        let (path, own) = (
            files.join(&files.home(), "a.docx"),
            files.join(&files.home(), "b"),
        );
        let attributes = Attributes {
            modified: Some(1_700_000_000_000),
            downloaded: true,
            ..Attributes::default()
        };
        put(&files, &path, b"um", attributes).await;
        assert!(mark(&path).unwrap().contains("ZoneId=3"));
        // A marca não pode parecer uma edição, nem mudar o conteúdo.
        let entry = files.stat(&path).await.unwrap();
        assert_eq!((entry.size, entry.modified), (2, attributes.modified));
        put(&files, &own, b"um", Attributes::default()).await;
        assert!(mark(&own).is_err());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn drives_are_above_the_roots() {
        let files = LocalFiles::new(std::env::temp_dir());
        assert_eq!(files.parent("C:\\").as_deref(), Some(DRIVES));
        assert_eq!(files.parent(DRIVES), None);
        let drives = files.list(DRIVES).await.unwrap();
        assert!(drives.iter().any(|d| d.name == "C:\\"));
        assert_eq!(files.join(DRIVES, "C:\\"), "C:\\");
        assert_eq!(files.resolve("C:").await.unwrap(), "C:\\");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn keeps_the_permissions_of_a_replaced_file() {
        let dir = tempfile::tempdir().unwrap();
        let files = LocalFiles::new(dir.path().to_path_buf());
        let path = files.join(&files.home(), "script");
        let attributes = Attributes {
            mode: Some(0o700),
            ..Attributes::default()
        };
        put(&files, &path, b"1", attributes).await;
        assert_eq!(files.stat(&path).await.unwrap().mode, Some(0o700));
        put(&files, &path, b"2", Attributes::default()).await;
        assert_eq!(files.stat(&path).await.unwrap().mode, Some(0o700));
    }

    impl LocalFiles {
        fn home(&self) -> String {
            self.home.to_string_lossy().into_owned()
        }
    }
}
