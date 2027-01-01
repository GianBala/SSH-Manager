#![allow(clippy::unwrap_used)]
use std::sync::Mutex;

use sshm_domain::snippet::SnippetDraft;
use sshm_domain::tunnel::{TunnelDraft, Way};

use super::*;
use crate::fakes::{MemoryHosts, MemoryKeys, MemorySnippets, MemoryTunnels, draft, key_name};
use crate::lock;
use crate::ports::BackupFileError;

#[derive(Default)]
struct MemoryFile(Mutex<Option<(String, BackupContent)>>);

impl BackupFile for MemoryFile {
    fn write(
        &self,
        _: &Path,
        password: &Secret,
        content: &BackupContent,
    ) -> Result<(), BackupFileError> {
        *lock(&self.0) = Some((password.expose().into(), content.clone()));
        Ok(())
    }
    fn read(&self, _: &Path, password: &Secret) -> Result<BackupContent, BackupFileError> {
        match lock(&self.0).clone() {
            Some((expected, content)) if expected == password.expose() => Ok(content),
            _ => Err(BackupFileError::WrongPassword),
        }
    }
}

fn computer(file: &Arc<MemoryFile>) -> Backup {
    Backup {
        hosts: Arc::new(MemoryHosts::default()),
        keys: Arc::new(MemoryKeys::default()),
        snippets: Arc::new(MemorySnippets::default()),
        tunnels: Arc::new(MemoryTunnels::default()),
        file: Arc::clone(file) as _,
    }
}

/// Um computador com um host que usa uma chave, um snippet e um túnel, e o backup dele.
fn saved() -> (Backup, Arc<MemoryFile>) {
    let file = Arc::default();
    let here = computer(&file);
    here.keys
        .restore(
            &key_name("trabalho"),
            &Secret::new("chave do trabalho"),
            None,
        )
        .unwrap();
    let snippet = here
        .snippets
        .insert(&SnippetDraft {
            name: "Disco".into(),
            command: "df -h".into(),
        })
        .unwrap();
    let mut details = draft("servidor");
    details.auth = HostAuth::Key(key_name("trabalho"));
    details.snippet = Some(snippet.id);
    let host = here.hosts.insert(&details).unwrap();
    here.tunnels
        .insert(&TunnelDraft {
            name: "Banco".into(),
            local_port: 5433,
            host: host.id,
            way: Way::Local {
                destination: "localhost:5432".parse().unwrap(),
            },
        })
        .unwrap();
    here.export(Path::new("x"), &password()).unwrap();
    (here, file)
}

fn password() -> Secret {
    Secret::new("senha do backup")
}

const ALL: Count = Count {
    hosts: 1,
    keys: 1,
    snippets: 1,
    tunnels: 1,
};

#[test]
fn moves_everything_to_another_computer() {
    let (here, file) = saved();
    let there = computer(&file);
    let restore = || there.restore(Path::new("x"), &password()).unwrap();
    assert_eq!(restore(), ALL);
    assert_eq!(there.hosts.list().unwrap(), here.hosts.list().unwrap());
    assert_eq!(there.tunnels.list().unwrap(), here.tunnels.list().unwrap());
    // Repetir não duplica nada.
    assert_eq!(restore(), Count::default());
}

#[test]
fn never_replaces_what_is_already_here() {
    let (_, file) = saved();
    let there = computer(&file);
    there
        .keys
        .restore(&key_name("trabalho"), &Secret::new("outra chave"), None)
        .unwrap();
    let mine = there.hosts.insert(&draft("meu")).unwrap();
    // O identificador é o mesmo do host do backup: vale o que está aqui.
    assert_eq!(mine.id, "h0");
    let added = there.restore(Path::new("x"), &password()).unwrap();
    assert_eq!(added, Count { hosts: 0, ..ALL });
    assert_eq!(there.hosts.list().unwrap(), [mine]);
    let read = |name| there.keys.text(&key_name(name)).unwrap();
    assert_eq!(read("trabalho").expose(), "outra chave");
    assert_eq!(read("trabalho-2").expose(), "chave do trabalho");
}

#[test]
fn hosts_follow_a_key_that_got_another_name() {
    let (_, file) = saved();
    let there = computer(&file);
    there
        .keys
        .restore(&key_name("trabalho"), &Secret::new("outra chave"), None)
        .unwrap();
    there.restore(Path::new("x"), &password()).unwrap();
    let host = &there.hosts.list().unwrap()[0];
    assert_eq!(host.details.auth, HostAuth::Key(key_name("trabalho-2")));
}

#[test]
fn asks_for_a_reasonable_password() {
    let (here, _) = saved();
    let short = here.export(Path::new("x"), &Secret::new("1234567"));
    assert!(matches!(short, Err(BackupError::ShortPassword)));
    let wrong = here.restore(Path::new("x"), &Secret::new("outra senha"));
    assert!(matches!(
        wrong,
        Err(BackupError::File(BackupFileError::WrongPassword))
    ));
}
