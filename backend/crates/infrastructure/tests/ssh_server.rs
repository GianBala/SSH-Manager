//! Testes contra um servidor OpenSSH real e descartável.
//!
//! docker build -t sshm-sshd-teste crates/infrastructure/tests/sshd
//! docker run -d --rm -p 127.0.0.1:2222:22 sshm-sshd-teste
//! cargo test -p sshm-infrastructure --test ssh_server -- --ignored

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey, key::safe_rng};
use sshm_application::ports::{ConnectError, Credential, EndReason, ServerKeyStore, TerminalSink};
use sshm_application::terminal_sessions::{OpenError, SessionId, TerminalSessions};
use sshm_domain::secret::Secret;
use sshm_domain::target::Target;
use sshm_domain::terminal::TerminalSize;
use sshm_infrastructure::known_hosts::KnownHostsFile;
use sshm_infrastructure::ssh::RusshConnector;
use tokio::sync::{mpsc, watch};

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

struct App {
    sessions: Arc<TerminalSessions>,
    dir: tempfile::TempDir,
}

struct Opened {
    app: Arc<TerminalSessions>,
    id: SessionId,
    screen: Arc<Screen>,
}

fn target() -> Target {
    let port = std::env::var("SSHM_TEST_PORT").map_or(2222, |p| p.parse().unwrap());
    Target::new("127.0.0.1", port, "teste").unwrap()
}

fn password(value: &str) -> Credential {
    Credential::Password(Secret::new(value))
}

impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = KnownHostsFile::new(dir.path().join("known_hosts"));
        Self {
            sessions: Arc::new(TerminalSessions::new(
                Arc::new(RusshConnector),
                Arc::new(store),
            )),
            dir,
        }
    }

    async fn try_open(&self, credential: &Credential) -> Result<Opened, OpenError> {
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
            .open(&target(), credential, size, Arc::clone(&screen) as _)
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
    async fn open(&self, credential: &Credential) -> Result<Opened, OpenError> {
        match self.try_open(credential).await {
            Err(OpenError::UnknownServer { presented }) => {
                self.sessions
                    .trust(target().endpoint(), &presented.fingerprint)
                    .unwrap();
                self.try_open(credential).await
            }
            other => other,
        }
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
async fn password_login_runs_commands_and_reports_the_exit_code() {
    let app = App::new();
    let s = app.open(&password("senha-de-teste")).await.unwrap();
    s.send("stty size; echo cor=$TERM acentuação\n").await;
    s.wait_for("31 97").await;
    s.wait_for("cor=xterm-256color acentuação").await;
    s.app
        .resize(s.id, TerminalSize::new(120, 40))
        .await
        .unwrap();
    s.send("stty size\n").await;
    s.wait_for("40 120").await;
    s.send("exit 7\n").await;
    assert_eq!(s.wait_end().await, EndReason::Exited(7));
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn wrong_password_is_refused() {
    let error = App::new().open(&password("errada")).await.err().unwrap();
    assert!(
        matches!(
            error,
            OpenError::Connect(ConnectError::AuthenticationFailed)
        ),
        "{error:?}"
    );
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn protected_key_needs_its_passphrase() {
    let app = App::new();
    let key = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap();
    let path: PathBuf = app.dir.path().join("chave");
    let locked = key.encrypt(&mut safe_rng(), "frase").unwrap();
    std::fs::write(&path, locked.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();

    let s = app.open(&password("senha-de-teste")).await.unwrap();
    let public = key.public_key().to_openssh().unwrap();
    s.send(&format!(
        "umask 077; echo '{public}' >> ~/.ssh/authorized_keys; echo pro''nto\n"
    ))
    .await;
    s.wait_for("pronto").await;

    let with = |passphrase: Option<&str>| Credential::KeyFile {
        path: path.clone(),
        passphrase: passphrase.map(Secret::new),
    };
    for wrong in [None, Some("outra")] {
        let error = app.open(&with(wrong)).await.err().unwrap();
        assert!(
            matches!(error, OpenError::Connect(ConnectError::PassphraseRequired)),
            "{error:?}"
        );
    }
    let s = app.open(&with(Some("frase"))).await.unwrap();
    s.send("echo entrou-$((40+2))\n").await;
    s.wait_for("entrou-42").await;
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn server_known_only_by_rsa_key_is_recognized() {
    let app = App::new();
    let endpoint = target().endpoint().clone();
    let s = app.open(&password("senha-de-teste")).await.unwrap();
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

    let path = app.dir.path().join("known_hosts");
    std::fs::write(
        &path,
        format!("[127.0.0.1]:{} ssh-rsa {rsa}\n", endpoint.port()),
    )
    .unwrap();
    assert_eq!(
        KnownHostsFile::new(path).recorded(&endpoint).unwrap()[0].algorithm,
        "ssh-rsa"
    );
    app.try_open(&password("senha-de-teste")).await.unwrap();
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn heavy_output_arrives_complete_and_can_be_interrupted() {
    let app = App::new();
    let s = app.open(&password("senha-de-teste")).await.unwrap();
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
