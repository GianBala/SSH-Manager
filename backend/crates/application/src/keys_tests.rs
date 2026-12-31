#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{Config, World, key_name};
use crate::lock;
use crate::ports::{SecretId, SecretVault};

fn keys(w: &World) -> Keys {
    keys_with(w, "")
}

fn keys_with(w: &World, config: &'static str) -> Keys {
    Keys::new(
        Arc::clone(&w.keys) as _,
        Arc::new(Config(config)),
        Arc::clone(&w.hosts) as _,
        Arc::clone(&w.connections),
        w.secrets.clone(),
    )
}

fn use_key(w: &World, name: &str) {
    let mut details = w.saved_host().details;
    details.auth = HostAuth::Key(key_name(name));
    w.hosts.update(&w.host, &details).unwrap();
}

#[tokio::test]
async fn hosts_follow_a_renamed_key() {
    let w = World::new();
    w.keys.add("antiga");
    use_key(&w, "antiga");
    keys(&w)
        .rename(key_name("antiga"), key_name("nova"))
        .await
        .unwrap();
    assert_eq!(w.saved_host().details.auth, HostAuth::Key(key_name("nova")));
}

#[tokio::test]
async fn rename_is_undone_when_hosts_cannot_follow() {
    let w = World::new();
    w.keys.add("antiga");
    *lock(&w.hosts.broken) = true;
    assert!(
        keys(&w)
            .rename(key_name("antiga"), key_name("nova"))
            .await
            .is_err()
    );
    assert_eq!(keys(&w).list().await.unwrap()[0].name, key_name("antiga"));
}

#[tokio::test]
async fn deleting_a_key_forgets_its_passphrase_and_frees_hosts() {
    let w = World::new();
    w.keys.add("velha");
    use_key(&w, "velha");
    let id = SecretId::KeyPassphrase("SHA256:velha".into());
    w.vault.set(&id, &Secret::new("frase")).unwrap();
    keys(&w).delete(key_name("velha")).await.unwrap();
    assert_eq!(w.vault.peek(&id), None);
    assert_eq!(w.saved_host().details.auth, HostAuth::Password);
}

#[tokio::test]
async fn installed_key_is_used_only_after_the_server_accepts_it() {
    let w = World::ready();
    w.keys.add("nova");
    *lock(&w.server.command_answer) = Some((0, "Bem-vindo!\nadded\n".into()));

    // O servidor gravou a linha, mas não aceita a chave (por exemplo, por configuração).
    w.user.will_answer(&["frase"], false);
    let installed = keys(&w).install(key_name("nova"), &w.host).await.unwrap();
    assert_eq!(
        installed,
        Installed {
            added: true,
            in_use: false
        }
    );
    assert_eq!(w.saved_host().details.auth, HostAuth::Password);
    let (command, input) = lock(&w.server.commands)[0].clone();
    assert!(command.starts_with("sh -c '"));
    assert_eq!(input, "ssh-ed25519 AAAAnova nova\n");

    use crate::ports::KeyStore;
    lock(&w.server.accepted_keys).push(w.keys.path(&key_name("nova")));
    *lock(&w.server.command_answer) = Some((0, "present\n".into()));
    w.user.will_answer(&["frase"], false);
    let installed = keys(&w).install(key_name("nova"), &w.host).await.unwrap();
    assert_eq!(
        installed,
        Installed {
            added: false,
            in_use: true
        }
    );
    assert_eq!(w.saved_host().details.auth, HostAuth::Key(key_name("nova")));
}

#[tokio::test]
async fn installing_keeps_what_was_edited_meanwhile() {
    // Outro nome não muda o servidor; com outro endereço, o teste da chave não vale mais.
    for (name, address, in_use) in [("novo", "servidor", true), ("novo", "outro", false)] {
        let w = World::ready();
        w.keys.add("nova");
        lock(&w.server.accepted_keys).push(w.keys.path(&key_name("nova")));
        *lock(&w.server.command_answer) = Some((0, "added\n".into()));
        w.user.will_answer(&["frase"], false);
        let mut edited = w.saved_host().details;
        edited.name = name.into();
        edited.address = address.into();
        let (hosts, id, details) = (Arc::clone(&w.hosts), w.host.clone(), edited.clone());
        *lock(&w.server.during_command) = Some(Box::new(move || {
            hosts.update(&id, &details).unwrap();
        }));
        let installed = keys(&w).install(key_name("nova"), &w.host).await.unwrap();
        assert_eq!(installed.in_use, in_use);
        if in_use {
            edited.auth = HostAuth::Key(key_name("nova"));
        }
        assert_eq!(w.saved_host().details, edited);
    }
}

#[tokio::test]
async fn says_who_cites_a_key_in_the_ssh_config() {
    let w = World::new();
    w.keys.add("nova");
    w.keys.add("livre");
    let keys = keys_with(&w, "Host web\n IdentityFile ~/.ssh/nova\nHost b\n User x\n");
    assert_eq!(keys.cited_by(key_name("nova")).await.unwrap(), ["web"]);
    assert!(keys.cited_by(key_name("livre")).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_windows_server_is_recognized_before_installing() {
    let w = World::ready();
    w.keys.add("nova");
    *lock(&w.server.software) = "SSH-2.0-OpenSSH_for_Windows_9.5";
    let result = keys(&w).install(key_name("nova"), &w.host).await;
    assert!(matches!(result, Err(InstallError::WindowsServer)));
    assert!(lock(&w.server.commands).is_empty());
}

#[tokio::test]
async fn refused_installation_changes_nothing() {
    let w = World::ready();
    w.keys.add("nova");
    *lock(&w.server.command_answer) = Some((5, String::new()));
    let result = keys(&w).install(key_name("nova"), &w.host).await;
    assert!(matches!(result, Err(InstallError::Refused(Some(5)))));
    assert_eq!(w.saved_host().details.auth, HostAuth::Password);
}

#[test]
fn install_script_survives_other_shells() {
    assert!(!INSTALL_SCRIPT.contains(['\'', '!', '\n']));
}
