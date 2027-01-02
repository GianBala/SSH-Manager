//! Conexão, credenciais, chaves e terminal.

use super::app::*;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use russh::keys::{Algorithm, PrivateKey, key::safe_rng};
use russh::server::{self, Auth, Response};
use sshm_application::connections::OpenError;
use sshm_application::keys::Installed;
use sshm_application::ports::*;
use sshm_domain::host::{HostAuth, HostId};
use sshm_domain::key::KeyKind;
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::terminal::TerminalSize;

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn saved_password_opens_a_working_terminal() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    let s = app.open(&host).await.unwrap();
    s.send("stty size; echo cor=$TERM acentuação\n").await;
    s.wait_for("31 97").await;
    s.wait_for("cor=xterm-256color acentuação").await;
    s.app
        .resize(s.id, TerminalSize::new(120, 40))
        .await
        .unwrap();
    s.send("stty size\n").await;
    s.wait_for("40 120").await;
    app.wait_os(&host, Os::Alpine).await;
    s.send("exit 7\n").await;
    assert_eq!(s.wait_end().await, EndReason::Exited(7));
    assert!(app.asked().is_empty());
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn wrong_password_is_asked_again_and_the_right_one_is_saved() {
    let app = App::new();
    let host = app.host(COMMON, HostAuth::Password).await;
    app.will_answer("errada", true);
    app.will_answer(PASSWORD, true);
    app.open(&host).await.unwrap();
    assert_eq!(app.asked().len(), 2);
    app.open(&host).await.unwrap();
    assert!(app.asked().is_empty(), "deveria usar a senha guardada");
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn password_is_refused_after_three_attempts() {
    let app = App::new();
    let host = app.host(COMMON, HostAuth::Password).await;
    for _ in 0..3 {
        app.will_answer("errada", true);
    }
    let error = app.open(&host).await.err().unwrap();
    assert!(
        matches!(
            error,
            OpenError::Connect(ConnectError::AuthenticationFailed(_))
        ),
        "{error:?}"
    );
    assert_eq!(app.hosts.has_password(&host).await.unwrap(), Some(false));
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn installs_a_protected_key_without_touching_the_others() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    let s = app.open(&host).await.unwrap();
    // Última linha sem quebra: instalar emendando nela estragaria as duas chaves.
    let mark = format!("marca-{}", std::process::id());
    s.send(&format!(
        "umask 077; echo '# {mark}' >> ~/.ssh/authorized_keys; printf 'ssh-rsa AAAA {mark}' >> ~/.ssh/authorized_keys; echo pro''nto\n"
    ))
    .await;
    s.wait_for("pronto").await;

    let name = key_name("nova");
    let frase = Some(Secret::new("frase"));
    let key = app
        .keys
        .generate(name.clone(), KeyKind::Ed25519, frase)
        .await
        .unwrap();
    app.will_answer("errada", false);
    app.will_answer("frase", true);
    let installed = app.keys.install(name.clone(), &host).await.unwrap();
    assert_eq!(
        installed,
        Installed {
            added: true,
            in_use: true
        }
    );
    assert_eq!(app.asked().len(), 2);
    assert_eq!(app.saved(&host).details.auth, HostAuth::Key(name.clone()));

    // De novo: não duplica, e a passphrase já está no cofre.
    let installed = app.keys.install(name, &host).await.unwrap();
    assert_eq!(
        installed,
        Installed {
            added: false,
            in_use: true
        }
    );
    assert!(app.asked().is_empty());

    let blob = key
        .public
        .unwrap()
        .line
        .split(' ')
        .nth(1)
        .unwrap()
        .to_owned();
    let s = app.open(&host).await.unwrap();
    s.send(&format!(
        "echo vezes=$(grep -c '{blob}' ~/.ssh/authorized_keys) antes=$(grep -c '{mark}$' ~/.ssh/authorized_keys)\n"
    ))
    .await;
    s.wait_for("vezes=1 antes=2").await;
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn key_unknown_to_the_server_is_refused() {
    let app = App::new();
    let name = key_name("a");
    app.keys
        .generate(name.clone(), KeyKind::Ed25519, None)
        .await
        .unwrap();
    let host = app.host(COMMON, HostAuth::Key(name)).await;
    let error = app.open(&host).await.err().unwrap();
    assert!(
        matches!(
            error,
            OpenError::Connect(ConnectError::AuthenticationFailed(_))
        ),
        "{error:?}"
    );
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn restricted_server_keeps_the_terminal_when_it_refuses_extra_channels() {
    let app = App::new();
    let host = app.host_with_password(ONE_CHANNEL).await;
    let s = app.open(&host).await.unwrap();
    app.wait_os(&host, Os::Generic).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    s.send("echo segue-$((40+2))\n").await;
    s.wait_for("segue-42").await;
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn post_quantum_exchange_works_and_falls_back_to_classic() {
    let app = App::new();
    for port in [POST_QUANTUM_ONLY, CLASSIC_ONLY] {
        let host = app.host_with_password(port).await;
        app.open(&host)
            .await
            .unwrap_or_else(|e| panic!("porta {port}: {e:?}"));
    }
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn saved_password_answers_a_password_challenge() {
    let app = App::new();
    let host = app.host_with_password(CHALLENGE_ONLY).await;
    app.open(&host).await.unwrap();
    assert!(app.asked().is_empty());
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn key_followed_by_a_second_factor() {
    let app = App::new();
    let name = key_name("dupla");
    app.keys
        .generate(name.clone(), KeyKind::Ed25519, None)
        .await
        .unwrap();
    let common = app.host_with_password(COMMON).await;
    app.open(&common).await.unwrap();
    app.keys.install(name.clone(), &common).await.unwrap();

    let host = app.host(KEY_THEN_CHALLENGE, HostAuth::Key(name)).await;
    app.will_answer(PASSWORD, false);
    app.open(&host).await.unwrap();
    assert_eq!(app.asked().len(), 1);
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn server_known_only_by_rsa_key_is_recognized() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    let s = app.open(&host).await.unwrap();
    s.send("cat /etc/ssh/ssh_host_rsa_key.pub; echo f''im\n")
        .await;
    s.wait_for("fim").await;
    let text = String::from_utf8_lossy(&s.screen.text.lock().unwrap()).replace(['\r', '\n'], " ");
    let rsa = text
        .split(' ')
        .skip_while(|w| !w.ends_with("ssh-rsa"))
        .nth(1)
        .unwrap()
        .to_owned();

    let path = app.dir.path().join("ssh/known_hosts");
    std::fs::write(&path, format!("[127.0.0.1]:{COMMON} ssh-rsa {rsa}\n")).unwrap();
    app.try_open(&host).await.unwrap();

    // Uma chave que não é a do servidor bloqueia, até o usuário aceitar a troca.
    let other = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap();
    let other = other.public_key().to_openssh().unwrap();
    std::fs::write(&path, format!("[127.0.0.1]:{COMMON} {other}\n")).unwrap();
    let Err(OpenError::ServerChanged { presented, .. }) = app.try_open(&host).await else {
        panic!("deveria bloquear");
    };
    app.connections
        .trust(&host, &presented.fingerprint, true)
        .unwrap();
    app.try_open(&host).await.unwrap();
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn heavy_output_arrives_complete_and_can_be_interrupted() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    let s = app.open(&host).await.unwrap();
    s.send("stty -onlcr; clear; head -c 30000000 /dev/zero | tr '\\0' 'x'; echo f''im\n")
        .await;
    s.wait_for("fim").await;
    let total = *s.screen.total.borrow();
    assert!((30_000_000..30_002_000).contains(&total), "recebeu {total}");

    s.send("yes\n").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.send("\u{3}").await;
    s.send("echo volt''ou\n").await;
    s.wait_for("voltou").await;
}

/// Servidor mínimo que pede um código de verificação, para não depender de um PAM configurado.
#[derive(Clone)]
struct CodeServer;

impl server::Handler for CodeServer {
    type Error = russh::Error;

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        Ok(match response {
            None => Auth::Partial {
                name: Cow::Borrowed("Dois fatores"),
                instructions: Cow::Borrowed("Abra o autenticador"),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Verification code: "), true)]),
            },
            Some(mut answers) => {
                if answers.next().is_some_and(|a| a.as_ref() == b"123456") {
                    Auth::Accept
                } else {
                    Auth::reject()
                }
            }
        })
    }
}

/// Servidor que não aceita nem recusa: sempre faz mais uma pergunta, ou manda um pedido vazio.
#[derive(Clone)]
struct EndlessServer {
    empty: bool,
}

impl server::Handler for EndlessServer {
    type Error = russh::Error;

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        _response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let prompts = match self.empty {
            true => vec![],
            false => vec![(Cow::Borrowed("Verification code: "), true)],
        };
        Ok(Auth::Partial {
            name: Cow::Borrowed(""),
            instructions: Cow::Borrowed(""),
            prompts: Cow::Owned(prompts),
        })
    }
}

/// Atende por desafio em uma porta livre, e devolve qual.
async fn serve<H: server::Handler<Error = russh::Error> + Clone + Send + 'static>(
    handler: H,
) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut config = server::Config::default();
    config.keys = vec![PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap()];
    config.methods = russh::MethodSet::empty();
    config.methods.push(russh::MethodKind::KeyboardInteractive);
    let config = Arc::new(config);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (config, handler) = (Arc::clone(&config), handler.clone());
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, stream, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    port
}

/// Um host que aponta para a porta, com a identidade do servidor já aceita.
async fn trusted(app: &App, port: u16) -> HostId {
    let host = app.host(port, HostAuth::Password).await;
    let Err(OpenError::UnknownServer { presented }) = app.connections.connect(&host).await else {
        panic!("deveria pedir confirmação");
    };
    app.connections
        .trust(&host, &presented.fingerprint, false)
        .unwrap();
    host
}

#[tokio::test]
async fn a_server_cannot_ask_forever() {
    for empty in [false, true] {
        let app = App::new();
        let host = trusted(&app, serve(EndlessServer { empty }).await).await;
        for _ in 0..100 {
            app.will_answer("1", false);
        }
        let connecting = app.connections.connect(&host);
        let result = tokio::time::timeout(Duration::from_secs(10), connecting).await;
        let error = result.expect("o servidor ainda está perguntando");
        let error = error.err().unwrap();
        assert!(error.to_string().contains("perguntas demais"), "{error}");
        // Uma sessão que caiu não pode ficar voltando a ele.
        assert!(!error.may_pass());
        assert_eq!(app.asked().len(), if empty { 0 } else { 29 });
    }
}

#[tokio::test]
async fn verification_code_is_asked_and_never_saved() {
    let app = App::new();
    let host = trusted(&app, serve(CodeServer).await).await;
    app.will_answer("123456", true);
    app.connections.connect(&host).await.unwrap();
    let expected = Question::Challenge {
        host: "teste".into(),
        title: "Dois fatores".into(),
        instructions: "Abra o autenticador".into(),
        prompts: vec![ChallengePrompt {
            text: "Verification code: ".into(),
            visible: true,
        }],
    };
    assert_eq!(app.asked(), [expected]);
    assert_eq!(app.hosts.has_password(&host).await.unwrap(), Some(false));
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn only_a_drop_is_seen_as_a_drop() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    for (command, end) in [
        // O processo que atende a conexão morre, e ela cai com ele.
        ("kill -9 $PPID\n", EndReason::Lost),
        // Só o shell morre, com a conexão de pé.
        ("kill -9 $$\n", EndReason::Closed),
        // É como Este computador encerra a conexão de alguém.
        ("kill -HUP $$\n", EndReason::Closed),
        ("exit\n", EndReason::Exited(0)),
    ] {
        let s = app.open(&host).await.unwrap();
        s.send("echo pro''nto\n").await;
        s.wait_for("pronto").await;
        s.send(command).await;
        assert_eq!(s.wait_end().await, end, "{command}");
    }
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn a_session_is_reopened_without_asking() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    app.open(&host).await.unwrap();
    let s = app.reopen(&host).await.unwrap();
    s.send("echo de $((40+2))\n").await;
    s.wait_for("de 42").await;

    // Com código de verificação, só o usuário pode entrar de novo.
    let host = app.host_with_password(CHALLENGE_ONLY).await;
    app.open(&host).await.unwrap();
    app.reopen(&host).await.unwrap();
    app.asked();
    app.hosts.set_password(&host, None).await.unwrap();
    let error = app.reopen(&host).await.err().unwrap();
    assert!(matches!(error, OpenError::NeedsUser), "{error:?}");
    // Uma porta sem ninguém é uma falha que pode passar.
    let nowhere = app.host_with_password(1).await;
    let error = app.reopen(&nowhere).await.err().unwrap();
    assert!(error.may_pass(), "{error:?}");
    assert!(app.asked().is_empty());
}
