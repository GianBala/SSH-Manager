//! Testes contra um servidor OpenSSH real e descartável.
//!
//! docker build -t sshm-sshd-teste crates/infrastructure/tests/sshd
//! docker run -d --rm -p 127.0.0.1:2222:22 -p 127.0.0.1:2201-2205:2201-2205 sshm-sshd-teste
//! cargo test -p sshm-infrastructure --test ssh_server -- --ignored

#![allow(clippy::unwrap_used)]

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use russh::keys::{Algorithm, PrivateKey, key::safe_rng};
use russh::server::{self, Auth, Response};
use sshm_application::connections::{Connections, OpenError};
use sshm_application::hosts::Hosts;
use sshm_application::keys::{Installed, Keys};
use sshm_application::ports::*;
use sshm_application::secrets::Secrets;
use sshm_application::terminal_sessions::{SessionId, TerminalSessions};
use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::key::{KeyKind, KeyName};
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::terminal::TerminalSize;
use sshm_infrastructure::database::Database;
use sshm_infrastructure::known_hosts::KnownHostsFile;
use sshm_infrastructure::local_shell::PtyShell;
use sshm_infrastructure::ssh::RusshConnector;
use sshm_infrastructure::ssh_directory::SshDirectory;
use sshm_infrastructure::vault::FileVault;
use tokio::sync::{mpsc, watch};

/// Portas das variações do servidor; veja `sshd/servidores.sh`.
const COMMON: u16 = 2222;
const ONE_CHANNEL: u16 = 2201;
const POST_QUANTUM_ONLY: u16 = 2202;
const CLASSIC_ONLY: u16 = 2203;
const CHALLENGE_ONLY: u16 = 2204;
const KEY_THEN_CHALLENGE: u16 = 2205;

const PASSWORD: &str = "senha-de-teste";

struct Screen {
    text: Mutex<Vec<u8>>,
    total: watch::Sender<usize>,
    drawn: mpsc::UnboundedSender<usize>,
    end: watch::Sender<Option<EndReason>>,
}

impl TerminalSink for Screen {
    fn output(&self, data: Vec<u8>) {
        let _ = self.drawn.send(data.len());
        self.total.send_modify(|t| *t += data.len());
        let mut text = self.text.lock().unwrap();
        text.extend(data);
        let excess = text.len().saturating_sub(64 * 1024);
        text.drain(..excess);
    }
    fn ended(&self, reason: EndReason) {
        self.end.send_replace(Some(reason));
    }
}

/// Usuário que dá as respostas combinadas e, sem nenhuma, cancela.
#[derive(Default)]
struct User {
    answers: Mutex<VecDeque<(&'static str, bool)>>,
    asked: Mutex<Vec<Question>>,
}

#[async_trait]
impl UserInterface for User {
    async fn ask(&self, question: Question) -> Option<Answer> {
        self.asked.lock().unwrap().push(question);
        let (value, remember) = self.answers.lock().unwrap().pop_front()?;
        Some(Answer {
            values: vec![Secret::new(value)],
            remember,
        })
    }
    fn hosts_changed(&self) {}
}

/// O aplicativo inteiro, menos a tela, em uma pasta temporária.
struct App {
    dir: tempfile::TempDir,
    database: Arc<Database>,
    hosts: Hosts,
    keys: Keys,
    connections: Arc<Connections>,
    sessions: Arc<TerminalSessions>,
    user: Arc<User>,
}

struct Opened {
    app: Arc<TerminalSessions>,
    id: SessionId,
    screen: Arc<Screen>,
}

fn key_name(name: &str) -> KeyName {
    KeyName::new(name).unwrap()
}

impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join("ssh");
        let database = Arc::new(Database::open(&dir.path().join("dados.db")).unwrap());
        let folder = Arc::new(SshDirectory::new(ssh.clone(), dir.path().into()));
        let vault = Arc::new(FileVault::new(dir.path().join("cofre")));
        vault.unlock(&Secret::new("mestra")).unwrap();
        let user = Arc::new(User::default());
        let secrets = Secrets::new(vault, Arc::clone(&user) as _);
        let connections = Arc::new(Connections::new(
            Arc::new(RusshConnector),
            Arc::new(KnownHostsFile::new(ssh.join("known_hosts"))),
            Arc::clone(&database) as _,
            Arc::clone(&folder) as _,
            secrets.clone(),
            Arc::clone(&user) as _,
        ));
        Self {
            dir,
            hosts: Hosts::new(
                Arc::clone(&database) as _,
                Arc::clone(&folder) as _,
                Arc::clone(&folder) as _,
                secrets.clone(),
            ),
            keys: Keys::new(
                folder,
                Arc::clone(&database) as _,
                Arc::clone(&connections),
                secrets,
            ),
            sessions: Arc::new(TerminalSessions::new(
                Arc::clone(&connections),
                Arc::new(PtyShell::new(std::env::temp_dir())),
                Arc::clone(&database) as _,
                Arc::clone(&user) as _,
            )),
            connections,
            database,
            user,
        }
    }

    fn will_answer(&self, value: &'static str, remember: bool) {
        self.user
            .answers
            .lock()
            .unwrap()
            .push_back((value, remember));
    }

    fn asked(&self) -> Vec<Question> {
        std::mem::take(&mut self.user.asked.lock().unwrap())
    }

    async fn host(&self, port: u16, auth: HostAuth) -> HostId {
        let draft = HostDraft {
            name: "teste".into(),
            group: String::new(),
            address: "127.0.0.1".into(),
            port,
            user: "teste".into(),
            auth,
        };
        self.hosts.create(draft).unwrap().id
    }

    async fn host_with_password(&self, port: u16) -> HostId {
        let id = self.host(port, HostAuth::Password).await;
        self.hosts
            .set_password(&id, Some(Secret::new(PASSWORD)))
            .await
            .unwrap();
        id
    }

    fn saved(&self, id: &HostId) -> Host {
        self.database.get(id).unwrap().unwrap()
    }

    async fn try_open(&self, id: &HostId) -> Result<Opened, OpenError> {
        let (drawn, mut confirm) = mpsc::unbounded_channel();
        let screen = Arc::new(Screen {
            text: Mutex::default(),
            total: watch::Sender::new(0),
            drawn,
            end: watch::Sender::new(None),
        });
        let size = TerminalSize::new(97, 31);
        let id = self
            .sessions
            .open(id, size, Arc::clone(&screen) as _)
            .await?;
        let app = Arc::clone(&self.sessions);
        tokio::spawn(async move {
            while let Some(bytes) = confirm.recv().await {
                app.acknowledge(id, bytes);
            }
        });
        Ok(Opened {
            app: Arc::clone(&self.sessions),
            id,
            screen,
        })
    }

    /// Abre confirmando a identidade na primeira vez, como o usuário faria.
    async fn open(&self, id: &HostId) -> Result<Opened, OpenError> {
        match self.try_open(id).await {
            Err(OpenError::UnknownServer { presented }) => {
                self.connections
                    .trust(id, &presented.fingerprint, false)
                    .unwrap();
                self.try_open(id).await
            }
            other => other,
        }
    }

    async fn wait_os(&self, id: &HostId, expected: Os) {
        for _ in 0..50 {
            if self.saved(id).os == Some(expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("sistema identificado: {:?}", self.saved(id).os);
    }
}

impl Opened {
    async fn send(&self, text: &str) {
        self.app
            .write(self.id, text.as_bytes().to_vec())
            .await
            .unwrap();
    }

    async fn wait_for(&self, text: &str) {
        let mut total = self.screen.total.subscribe();
        let seen = total.wait_for(|_| {
            String::from_utf8_lossy(&self.screen.text.lock().unwrap()).contains(text)
        });
        let found = tokio::time::timeout(Duration::from_secs(10), seen)
            .await
            .is_ok();
        assert!(
            found,
            "não apareceu {text:?} em: {}",
            String::from_utf8_lossy(&self.screen.text.lock().unwrap())
        );
    }

    async fn wait_end(&self) -> EndReason {
        let mut end = self.screen.end.subscribe();
        let wait = end.wait_for(Option::is_some);
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    }
}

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

#[tokio::test]
async fn verification_code_is_asked_and_never_saved() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut config = server::Config::default();
    config.keys = vec![PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap()];
    config.methods = russh::MethodSet::empty();
    config.methods.push(russh::MethodKind::KeyboardInteractive);
    let config = Arc::new(config);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let config = Arc::clone(&config);
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, stream, CodeServer).await {
                    let _ = session.await;
                }
            });
        }
    });

    let app = App::new();
    let host = app.host(port, HostAuth::Password).await;
    let Err(OpenError::UnknownServer { presented }) = app.connections.connect(&host).await else {
        panic!("deveria pedir confirmação");
    };
    app.connections
        .trust(&host, &presented.fingerprint, false)
        .unwrap();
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
