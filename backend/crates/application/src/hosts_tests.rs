#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{World, draft, key_name};

struct Config(&'static str);

impl SshConfigSource for Config {
    fn read(&self) -> Result<String, StoreError> {
        Ok(self.0.into())
    }
    fn default_user(&self) -> String {
        "eu".into()
    }
}

fn hosts(w: &World, config: &'static str) -> Hosts {
    Hosts::new(
        Arc::clone(&w.hosts) as _,
        Arc::clone(&w.keys) as _,
        Arc::new(Config(config)),
        w.secrets.clone(),
    )
}

#[tokio::test]
async fn undo_brings_back_the_host_and_its_password() {
    let w = World::ready();
    let hosts = hosts(&w, "");
    let before = w.saved_host();
    hosts.remove(&w.host).await.unwrap();
    assert!(hosts.list().unwrap().is_empty());
    assert_eq!(w.vault.peek(&w.password_id()), None);

    hosts.restore(&w.host).await.unwrap();
    assert_eq!(hosts.list().unwrap(), [before]);
    assert_eq!(w.vault.peek(&w.password_id()).as_deref(), Some("certa"));
    assert!(matches!(
        hosts.restore(&w.host).await,
        Err(HostsError::NotFound)
    ));
}

#[tokio::test]
async fn password_can_be_saved_and_cleared() {
    let w = World::new();
    let hosts = hosts(&w, "");
    assert_eq!(hosts.has_password(&w.host).await.unwrap(), Some(false));
    hosts
        .set_password(&w.host, Some(Secret::new("x")))
        .await
        .unwrap();
    assert_eq!(hosts.has_password(&w.host).await.unwrap(), Some(true));
    hosts.set_password(&w.host, None).await.unwrap();
    assert_eq!(hosts.has_password(&w.host).await.unwrap(), Some(false));
    let missing = hosts
        .set_password(&"nada".into(), Some(Secret::new("x")))
        .await;
    assert!(matches!(missing, Err(HostsError::NotFound)));
}

#[tokio::test]
async fn preview_shows_everything_and_saves_nothing() {
    let w = World::new();
    w.keys.add("trabalho");
    w.hosts
        .insert(&HostDraft {
            user: "eu".into(),
            ..draft("10.0.0.1")
        })
        .unwrap();
    let hosts = hosts(
        &w,
        "Host web\n HostName 203.0.113.9\n User deploy\n IdentityFile ~/.ssh/trabalho\n\
         Host salvo\n HostName 10.0.0.1\n\
         Host fora\n IdentityFile /outra/pasta/chave\n ProxyJump web\n",
    );
    let before = hosts.list().unwrap();
    let found = hosts.preview_import().await.unwrap();
    assert_eq!(hosts.list().unwrap(), before);

    let web = &found[0];
    assert_eq!(
        (web.alias.as_str(), web.details.group.as_str()),
        ("web", "Importados")
    );
    assert_eq!(web.details.auth, HostAuth::Key(key_name("trabalho")));
    assert!(!web.already_saved && !web.key_not_found && !web.needs_proxy);
    assert!(found[1].already_saved);
    assert_eq!(found[1].details.user, "eu");
    assert!(found[2].key_not_found && found[2].needs_proxy);

    // Só entra o que foi escolhido, e o que já existe não é duplicado.
    let chosen = ["web".to_owned(), "salvo".to_owned()];
    assert_eq!(hosts.import(&chosen).await.unwrap(), 1);
    assert_eq!(hosts.import(&chosen).await.unwrap(), 0);
    assert_eq!(hosts.list().unwrap().len(), before.len() + 1);
}
