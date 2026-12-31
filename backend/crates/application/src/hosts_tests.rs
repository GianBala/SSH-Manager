#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{Config, World, draft, key_name};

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
async fn marks_favorite_folders() {
    let w = World::ready();
    let hosts = hosts(&w, "");
    for folder in ["/etc", "/srv", "/etc"] {
        hosts.set_favorite(&w.host, folder, true).unwrap();
    }
    let favorites = || w.saved_host().favorites;
    assert_eq!(favorites(), ["/srv", "/etc"]);
    hosts.set_favorite(&w.host, "/srv", false).unwrap();
    assert_eq!(favorites(), ["/etc"]);

    for n in 1..MAX_FAVORITES {
        hosts.set_favorite(&w.host, &format!("/{n}"), true).unwrap();
    }
    let error = hosts.set_favorite(&w.host, "/mais", true).unwrap_err();
    assert!(matches!(error, HostsError::TooManyFavorites));
    assert_eq!(favorites().len(), MAX_FAVORITES);
}

#[tokio::test]
async fn a_broken_vault_does_not_keep_the_host() {
    for operation in ["ler", "apagar"] {
        let w = World::ready();
        let hosts = hosts(&w, "");
        let before = w.saved_host();
        *lock(&w.vault.fails_to) = Some(operation);
        assert!(!hosts.remove(&w.host).await.unwrap(), "{operation}");
        assert!(hosts.list().unwrap().is_empty());

        *lock(&w.vault.fails_to) = None;
        hosts.restore(&w.host).await.unwrap();
        assert_eq!(hosts.list().unwrap(), [before]);
        assert_eq!(w.vault.peek(&w.password_id()).as_deref(), Some("certa"));
    }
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
    let found = hosts.preview_import("Importados").await.unwrap();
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
    assert_eq!(hosts.import(&chosen, "Importados").await.unwrap(), 1);
    assert_eq!(hosts.import(&chosen, "Importados").await.unwrap(), 0);
    assert_eq!(hosts.list().unwrap().len(), before.len() + 1);
}

#[tokio::test]
async fn a_password_is_not_sent_to_another_server() {
    let w = World::ready();
    let hosts = hosts(&w, "");
    let before = w.saved_host().details;
    let moved = HostDraft {
        user: "outra".into(),
        ..before.clone()
    };
    // O salvamento é automático, e cada tecla pode gravar um destino diferente.
    for user in ["o", "outra"] {
        let user = user.into();
        hosts
            .update(
                &w.host,
                HostDraft {
                    user,
                    ..before.clone()
                },
            )
            .unwrap();
    }
    assert_eq!(w.saved_host().details, moved);
    let elsewhere = || hosts.password_elsewhere(&w.host).unwrap();
    assert_eq!(elsewhere().as_deref(), Some("deploy@servidor:22"));
    assert!(w.connections.connect(&w.host).await.is_err());
    assert_eq!((w.user.asked().len(), w.logins()), (1, 0));

    // Desfazer volta a usá-la, sem perguntar.
    hosts.update(&w.host, before.clone()).unwrap();
    assert_eq!(elsewhere(), None);
    w.connections.connect(&w.host).await.unwrap();
    assert_eq!((w.user.asked().len(), w.logins()), (1, 1));

    // Aceita e guardada no destino novo, vale nele.
    hosts.update(&w.host, moved.clone()).unwrap();
    w.user.will_answer(&["certa"], true);
    w.connections.connect(&w.host).await.unwrap();
    w.connections.connect(&w.host).await.unwrap();
    assert_eq!((w.user.asked().len(), elsewhere()), (2, None));

    // O usuário também pode dizer que ela continua valendo, ou informar outra.
    hosts.update(&w.host, before.clone()).unwrap();
    hosts.keep_password(&w.host).unwrap();
    w.connections.connect(&w.host).await.unwrap();
    hosts.update(&w.host, moved).unwrap();
    hosts
        .set_password(&w.host, Some(Secret::new("certa")))
        .await
        .unwrap();
    w.connections.connect(&w.host).await.unwrap();
    assert_eq!(w.user.asked().len(), 2);
}

#[tokio::test]
async fn undoing_a_removal_does_not_free_the_password() {
    let w = World::ready();
    let hosts = hosts(&w, "");
    let port = 2222;
    let details = HostDraft {
        port,
        ..w.saved_host().details
    };
    hosts.update(&w.host, details).unwrap();
    hosts.remove(&w.host).await.unwrap();
    hosts.restore(&w.host).await.unwrap();
    let elsewhere = hosts.password_elsewhere(&w.host).unwrap();
    assert_eq!(elsewhere.as_deref(), Some("deploy@servidor:22"));
}
