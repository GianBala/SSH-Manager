//! Registro do que o aplicativo fez, para investigar uma falha depois que ela aconteceu.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jiff::ZonedDateTime;
use log::{LevelFilter, Log, Metadata, Record};

use crate::files;

const FILE_NAME: &str = "ssh-manager.log";
const MAX_SIZE: u64 = 1024 * 1024;
/// O arquivo atual e os anteriores a ele.
const MAX_FILES: usize = 3;
/// Uma mensagem maior que isto só pode ser conteúdo que não deveria estar aqui.
const MAX_MESSAGE: usize = 2000;
/// Só o que este aplicativo escreve. As bibliotecas registram endereços e nomes de usuário.
const OURS: [&str; 4] = [
    "sshm_domain",
    "sshm_application",
    "sshm_infrastructure",
    "ssh_manager",
];

struct Current {
    file: File,
    size: u64,
}

pub struct FileLog {
    path: PathBuf,
    current: Mutex<Current>,
}

impl FileLog {
    fn open(folder: &Path) -> io::Result<Self> {
        files::app_dir(folder)?;
        let path = folder.join(FILE_NAME);
        Ok(Self {
            current: Mutex::new(open(&path)?),
            path,
        })
    }

    fn numbered(&self, number: usize) -> PathBuf {
        self.path.with_extension(format!("{number}.log"))
    }

    fn append(&self, line: &str) -> io::Result<()> {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if current.size > 0 && current.size + line.len() as u64 > MAX_SIZE {
            for number in (1..MAX_FILES - 1).rev() {
                let _ = std::fs::rename(self.numbered(number), self.numbered(number + 1));
            }
            std::fs::rename(&self.path, self.numbered(1))?;
            *current = open(&self.path)?;
        }
        current.file.write_all(line.as_bytes())?;
        current.size += line.len() as u64;
        Ok(())
    }
}

/// O arquivo fica na pasta de dados do usuário, que no Windows já é fechada aos demais.
fn open(path: &Path) -> io::Result<Current> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    let size = file.metadata()?.len();
    Ok(Current { file, size })
}

/// Em uma linha só: o texto pode vir de um servidor, e não pode imitar outro registro.
fn one_line(message: &str) -> String {
    message
        .chars()
        .take(MAX_MESSAGE)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Log for FileLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let source = metadata.target().split("::").next().unwrap_or_default();
        OURS.contains(&source)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {:<5} {}\n",
            ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S%.3f %:z"),
            record.level(),
            one_line(&record.args().to_string())
        );
        // Um disco cheio não pode derrubar o aplicativo por causa do diagnóstico.
        let _ = self.append(&line);
    }

    fn flush(&self) {}
}

/// Passa a registrar em `folder`. Sem isso, tudo funciona, só não fica registrado.
pub fn start(folder: &Path) -> io::Result<()> {
    let log = FileLog::open(folder)?;
    log::set_boxed_logger(Box::new(log)).map_err(io::Error::other)?;
    log::set_max_level(LevelFilter::Info);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Level;

    fn write(log: &FileLog, target: &str, message: &str) {
        log.log(
            &Record::builder()
                .target(target)
                .level(Level::Warn)
                .args(format_args!("{message}"))
                .build(),
        );
    }

    #[test]
    fn records_only_this_application_and_one_line_each() {
        let dir = tempfile::tempdir().unwrap();
        let log = FileLog::open(&dir.path().join("logs")).unwrap();
        write(&log, "sshm_application::tunnels", "caiu\n2026 INFO falso");
        write(&log, "russh::client", "usuário e endereço");
        write(&log, "sshm_applicationx", "outra");
        let text = std::fs::read_to_string(&log.path).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.ends_with("WARN  caiu 2026 INFO falso\n"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn closes_the_folder_of_the_records() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(0o755)).unwrap();
        drop(FileLog::open(dir.path()).unwrap());
        let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn old_records_give_way_to_new_ones() {
        let dir = tempfile::tempdir().unwrap();
        let log = FileLog::open(dir.path()).unwrap();
        let line = "x".repeat(MAX_MESSAGE);
        for _ in 0..2500 {
            write(&log, "ssh_manager", &line);
        }
        write(&log, "ssh_manager", "última");
        let mut sizes: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .collect();
        sizes.sort_unstable();
        assert_eq!(sizes.len(), MAX_FILES);
        assert!(sizes.iter().all(|s| *s <= MAX_SIZE), "{sizes:?}");
        let text = std::fs::read_to_string(&log.path).unwrap();
        assert!(text.ends_with("última\n"));
    }

    #[test]
    fn continues_the_file_of_the_previous_run() {
        let dir = tempfile::tempdir().unwrap();
        for message in ["primeira", "segunda"] {
            write(&FileLog::open(dir.path()).unwrap(), "ssh_manager", message);
        }
        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert_eq!(text.lines().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn belongs_only_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = FileLog::open(dir.path()).unwrap();
        let mode = std::fs::metadata(&log.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
