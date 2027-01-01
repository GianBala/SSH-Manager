#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{MemoryVault, World, key_name, server_key};
use crate::ports::SecretVault;

fn password_question(retry: bool) -> Question {
    Question::Password {
        host: "servidor".into(),
        retry,
    }
}

#[tokio::test]
async fn unknown_server_needs_confirmation_before_any_credential() {
    let w = World::new();
    w.save_password("certa");
    let error = w.connections.connect(&w.host).await.err().unwrap();
    assert!(
        matches!(error, OpenError::UnknownServer { ref presented } if presented.fingerprint == "SHA256:real")
    );
    assert!(
        w.user.asked().is_empty(),
        "nenhuma senha pode ser pedida antes da confirmação"
    );

    w.connections.trust(&w.host, "SHA256:real", false).unwrap();
    w.connections.connect(&w.host).await.unwrap();
    assert_eq!(w.logins(), 1);
}

#[tokio::test]
async fn trust_only_accepts_the_key_the_server_presented() {
    let w = World::new();
    let trust = |fingerprint| w.connections.trust(&w.host, fingerprint, false);
    assert!(matches!(
        trust("SHA256:real"),
        Err(TrustError::NotPresented)
    ));
    w.connections.connect(&w.host).await.err().unwrap();
    assert!(matches!(
        trust("SHA256:outra"),
        Err(TrustError::NotPresented)
    ));
    assert!(w.server_keys.recorded(&w.endpoint()).unwrap().is_empty());
}

#[tokio::test]
async fn changed_server_is_blocked_until_explicitly_replaced() {
    let w = World::ready();
    *lock(&w.server.key) = server_key("SHA256:nova");
    let error = w.connections.connect(&w.host).await.err().unwrap();
    assert!(matches!(error, OpenError::ServerChanged { ref recorded, .. } if recorded.len() == 1));
    assert_eq!(w.logins(), 0);

    assert!(w.connections.trust(&w.host, "SHA256:nova", false).is_err());
    w.connections.trust(&w.host, "SHA256:nova", true).unwrap();
    assert_eq!(
        w.server_keys.recorded(&w.endpoint()).unwrap(),
        [server_key("SHA256:nova")]
    );
    w.connections.connect(&w.host).await.unwrap();
}

#[tokio::test]
async fn saved_password_is_used_without_asking() {
    let w = World::ready();
    w.connections.connect(&w.host).await.unwrap();
    assert!(w.user.asked().is_empty());
}

#[tokio::test]
async fn wrong_saved_password_is_asked_again_and_replaced() {
    let w = World::ready();
    w.save_password("antiga");
    w.user.will_answer(&["certa"], true);
    w.connections.connect(&w.host).await.unwrap();
    assert_eq!(w.user.asked(), [password_question(true)]);
    assert_eq!(w.vault.peek(&w.password_id()).as_deref(), Some("certa"));
}

#[tokio::test]
async fn only_an_accepted_password_reaches_the_vault() {
    let w = World::ready();
    w.vault.delete(&w.password_id()).unwrap();
    w.user.will_answer(&["errada"], true);
    let error = w.connections.connect(&w.host).await.err().unwrap();
    assert!(matches!(error, OpenError::Connect(ConnectError::Cancelled)));
    assert_eq!(
        w.user.asked(),
        [password_question(false), password_question(true)]
    );
    assert_eq!(w.vault.peek(&w.password_id()), None);

    w.user.will_answer(&["errada"], true);
    w.user.will_answer(&["certa"], false);
    w.connections.connect(&w.host).await.unwrap();
    assert_eq!(
        w.vault.peek(&w.password_id()),
        None,
        "o usuário não quis guardar"
    );
}

#[tokio::test]
async fn passphrase_is_remembered_by_key_not_by_name() {
    let w = World::ready();
    w.keys.add("trabalho");
    lock(&w.server.accepted_keys).push(w.keys.path(&key_name("trabalho")));
    let auth = HostAuth::Key(key_name("trabalho"));
    w.user.will_answer(&["frase"], true);
    w.connections
        .connect_with(&w.saved_host(), &auth)
        .await
        .unwrap();
    let id = SecretId::KeyPassphrase("SHA256:trabalho".into());
    assert_eq!(w.vault.peek(&id).as_deref(), Some("frase"));
    w.connections
        .connect_with(&w.saved_host(), &auth)
        .await
        .unwrap();
    assert_eq!(w.user.asked().len(), 1);
}

#[tokio::test]
async fn missing_key_or_address_is_reported_before_connecting() {
    let w = World::ready();
    let auth = HostAuth::Key(key_name("sumiu"));
    let error = w
        .connections
        .connect_with(&w.saved_host(), &auth)
        .await
        .err()
        .unwrap();
    assert!(matches!(error, OpenError::Key(KeyStoreError::NotFound(_))));

    let empty = w.hosts.insert(&crate::fakes::draft("")).unwrap();
    let error = w.connections.connect(&empty.id).await.err().unwrap();
    assert!(matches!(
        error,
        OpenError::Target(TargetError::EmptyAddress)
    ));
}

#[tokio::test]
async fn a_revoked_key_is_refused_and_cannot_be_trusted() {
    for known in [true, false] {
        let w = if known { World::ready() } else { World::new() };
        // Recusada antes de ser revogada, ela esperava a decisão do usuário.
        if !known {
            w.connections.connect(&w.host).await.err().unwrap();
        }
        lock(&w.server_keys.1).push("ssh-ed25519 SHA256:real vazou".into());
        let error = w.connections.connect(&w.host).await.err().unwrap();
        assert!(matches!(error, OpenError::ServerRevoked));
        assert_eq!((w.logins(), w.user.asked().len()), (0, 0));
        for replace in [true, false] {
            let trusted = w.connections.trust(&w.host, "SHA256:real", replace);
            assert!(matches!(trusted, Err(TrustError::NotPresented)));
        }
    }
}

#[tokio::test]
async fn the_server_cannot_disguise_its_questions() {
    let w = World::ready();
    let host = w.saved_host();
    let credentials = HostCredentials {
        host: &host,
        applies: true,
        hosts: w.hosts.as_ref(),
        key: None,
        secrets: &w.secrets,
        ui: Some(w.user.as_ref()),
        unanswered: Mutex::default(),
        to_remember: Mutex::default(),
    };
    let prompt = ChallengePrompt {
        text: "Código\x07: ".into(),
        visible: true,
    };
    let title = format!("a\u{202e}b{}", "x".repeat(MAX_TITLE));
    credentials
        .answers(title, "um\x1b[2J\ndois".into(), vec![prompt])
        .await;
    let [
        Question::Challenge {
            title,
            instructions,
            prompts,
            ..
        },
    ] = &w.user.asked()[..]
    else {
        panic!("nada foi perguntado");
    };
    assert!(title.starts_with("abx") && title.chars().count() == MAX_TITLE + 1);
    assert_eq!(
        (instructions.as_str(), prompts[0].text.as_str()),
        ("um[2J\ndois", "Código: ")
    );
}

/// Com PAM, o OpenSSH junta o menu das duas etapas à própria pergunta.
#[tokio::test]
async fn a_long_menu_is_shown_to_the_end() {
    let w = World::ready();
    let host = w.saved_host();
    let credentials = HostCredentials {
        host: &host,
        applies: true,
        hosts: w.hosts.as_ref(),
        key: None,
        secrets: &w.secrets,
        ui: Some(w.user.as_ref()),
        unanswered: Mutex::default(),
        to_remember: Mutex::default(),
    };
    let menu: String = (1..=20)
        .map(|n| format!(" {n}. Enviar o código para o aparelho {n}\n"))
        .collect();
    let menu = format!("{menu}\nOpção (1-20): ");
    for text in [menu.clone(), "x".repeat(MAX_MESSAGE + 1)] {
        let prompt = ChallengePrompt {
            text,
            visible: true,
        };
        credentials
            .answers(String::new(), String::new(), vec![prompt])
            .await;
    }
    let asked = w.user.asked();
    let [
        Question::Challenge { prompts: whole, .. },
        Question::Challenge { prompts: cut, .. },
    ] = &asked[..]
    else {
        panic!("faltou perguntar");
    };
    assert_eq!(whole[0].text, menu);
    assert_eq!(cut[0].text.chars().count(), MAX_MESSAGE + 1);
    assert!(cut[0].text.ends_with('…'));
}

#[tokio::test]
async fn reconnecting_never_asks_and_never_repeats_a_refused_password() {
    let w = World::ready();
    w.connections.reconnect(&w.host).await.unwrap();

    // Recusada uma vez, a senha não é tentada de novo.
    w.save_password("antiga");
    let error = w.connections.reconnect(&w.host).await.err().unwrap();
    assert!(matches!(error, OpenError::NeedsUser), "{error:?}");
    assert!(!error.may_pass());

    // Com o cofre bloqueado, a senha mestra também não é pedida.
    let locked = Arc::new(MemoryVault::locked("mestra"));
    let secrets = Secrets::new(locked as _, Arc::clone(&w.user) as _);
    let connections = Connections::new(
        Arc::new(Arc::clone(&w.server)),
        Arc::clone(&w.server_keys) as _,
        Arc::clone(&w.hosts) as _,
        Arc::clone(&w.keys) as _,
        secrets,
        Arc::clone(&w.user) as _,
    );
    let error = connections.reconnect(&w.host).await.err().unwrap();
    assert!(matches!(error, OpenError::NeedsUser), "{error:?}");
    assert!(w.user.asked().is_empty());
}
