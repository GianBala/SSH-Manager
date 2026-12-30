#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{World, key_name, server_key};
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
