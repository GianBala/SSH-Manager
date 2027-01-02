//! Saídas de terminal guardadas como arquivos de texto.

use std::io;
use std::path::PathBuf;

use sshm_application::ports::{StoreError, TranscriptStore};

use crate::files;

const MAX_COPIES: u32 = 1000;

pub struct TranscriptFolder(PathBuf);

impl TranscriptFolder {
    pub fn new(dir: PathBuf) -> Self {
        Self(dir)
    }
}

impl TranscriptStore for TranscriptFolder {
    fn save(&self, name: &str, text: &str) -> Result<PathBuf, StoreError> {
        let failed = |e: io::Error| StoreError(e.to_string());
        files::app_dir(&self.0).map_err(failed)?;
        for copy in 1..MAX_COPIES {
            let file = match copy {
                1 => format!("{name}.txt"),
                n => format!("{name} ({n}).txt"),
            };
            let path = self.0.join(file);
            // A saída de um servidor pode ter dados sensíveis: só o usuário lê.
            match files::create_private(&path, text.as_bytes()) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(failed(e)),
                Ok(()) => return Ok(path),
            }
        }
        Err(StoreError("há arquivos demais com este nome".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn saving_closes_the_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(0o755)).unwrap();
        TranscriptFolder::new(dir.path().into())
            .save("web", "um")
            .unwrap();
        let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn a_second_file_with_the_same_name_does_not_replace_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let folder = TranscriptFolder::new(dir.path().join("ssh-logs"));
        let first = folder.save("web", "um").unwrap();
        let second = folder.save("web", "dois").unwrap();
        assert_eq!(std::fs::read_to_string(first).unwrap(), "um");
        assert!(second.ends_with("web (2).txt"));
    }
}
