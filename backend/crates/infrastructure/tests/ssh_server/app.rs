//! O aplicativo montado como no uso real, menos a tela.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use sshm_application::connections::{Connections, OpenError};
use sshm_application::edits::EditStatus;
use sshm_application::hosts::Hosts;
use sshm_application::keys::Keys;
use sshm_application::ports::*;
use sshm_application::secrets::Secrets;
use sshm_application::terminal_sessions::{SessionId, TerminalSessions};
use sshm_application::transfers::TransferStatus;
use sshm_application::tunnels::TunnelStatus;
use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::key::KeyName;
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
pub const COMMON: u16 = 2222;
pub const ONE_CHANNEL: u16 = 2201;
pub const POST_QUANTUM_ONLY: u16 = 2202;
pub const CLASSIC_ONLY: u16 = 2203;
pub const CHALLENGE_ONLY: u16 = 2204;
pub const KEY_THEN_CHALLENGE: u16 = 2205;
pub const OPENS_TO_NETWORK: u16 = 2206;
pub const OPENS_AS_ASKED: u16 = 2207;
pub const NO_REVERSE: u16 = 2208;
pub const ONLY_REVERSE: u16 = 2209;

pub const PASSWORD: &str = "senha-de-teste";

pub struct Screen {
    pub text: Mutex<Vec<u8>>,
    pub total: watch::Sender<usize>,
    pub drawn: mpsc::UnboundedSender<usize>,
    pub refused: watch::Sender<bool>,
    end: watch::Sender<Option<EndReason>>,
}

impl TerminalSink for Screen {
    fn output(&self, data: Vec<u8>) {
        let _ = self.drawn.send(data.len());
        let received = data.len();
        {
            let mut text = self.text.lock().unwrap();
            text.extend(data);
            let excess = text.len().saturating_sub(64 * 1024);
            text.drain(..excess);
        }
        // Só depois de guardar: quem espera por um texto acorda aqui e já precisa encontrá-lo.
        self.total.send_modify(|t| *t += received);
    }
    fn refused(&self) {
        self.refused.send_replace(true);
    }
    fn ended(&self, reason: EndReason) {
        self.end.send_replace(Some(reason));
    }
}

/// Usuário que dá as respostas combinadas e, sem nenhuma, cancela.
#[derive(Default)]
pub struct User {
    pub answers: Mutex<VecDeque<(&'static str, bool)>>,
    pub asked: Mutex<Vec<Question>>,
    pub transfers: watch::Sender<Option<TransferStatus>>,
    pub tunnel: watch::Sender<Option<TunnelStatus>>,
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
    fn transfer_changed(&self, transfer: TransferStatus) {
        self.transfers.send_replace(Some(transfer));
    }
    fn edit_changed(&self, _: EditStatus) {}
    fn tunnel_changed(&self, status: TunnelStatus) {
        self.tunnel.send_replace(Some(status));
    }
}

/// O aplicativo inteiro, menos a tela, em uma pasta temporária.
pub struct App {
    pub dir: tempfile::TempDir,
    pub database: Arc<Database>,
    pub hosts: Hosts,
    pub keys: Keys,
    pub connections: Arc<Connections>,
    pub sessions: Arc<TerminalSessions>,
    pub user: Arc<User>,
}

pub struct Opened {
    pub app: Arc<TerminalSessions>,
    pub id: SessionId,
    pub screen: Arc<Screen>,
}

pub fn key_name(name: &str) -> KeyName {
    KeyName::new(name).unwrap()
}

impl App {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join("ssh");
        let database = Arc::new(Database::open(&dir.path().join("dados.db")).unwrap());
        let folder = Arc::new(SshDirectory::new(ssh.clone(), dir.path().into()));
        let vault = Arc::new(FileVault::new(dir.path().join("cofre")));
        vault.unlock(&Secret::new("mestra")).unwrap();
        let user = Arc::new(User::default());
        let secrets = Secrets::new(vault, Arc::clone(&user) as _);
        let connections = Arc::new(Connections::new(
            Arc::new(RusshConnector::default()),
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
                Arc::clone(&folder) as _,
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

    pub fn will_answer(&self, value: &'static str, remember: bool) {
        self.user
            .answers
            .lock()
            .unwrap()
            .push_back((value, remember));
    }

    pub fn asked(&self) -> Vec<Question> {
        std::mem::take(&mut self.user.asked.lock().unwrap())
    }

    pub async fn host(&self, port: u16, auth: HostAuth) -> HostId {
        let draft = HostDraft {
            name: "teste".into(),
            group: String::new(),
            address: "127.0.0.1".into(),
            port,
            user: "teste".into(),
            auth,
            snippet: None,
            folder: String::new(),
        };
        self.hosts.create(draft).unwrap().id
    }

    pub async fn host_with_password(&self, port: u16) -> HostId {
        let id = self.host(port, HostAuth::Password).await;
        self.hosts
            .set_password(&id, Some(Secret::new(PASSWORD)))
            .await
            .unwrap();
        id
    }

    pub fn saved(&self, id: &HostId) -> Host {
        HostRepository::get(self.database.as_ref(), id)
            .unwrap()
            .unwrap()
    }

    pub async fn try_open(&self, id: &HostId) -> Result<Opened, OpenError> {
        self.open_with(id, false).await
    }

    /// Refaz uma sessão, como depois de uma queda.
    pub async fn reopen(&self, id: &HostId) -> Result<Opened, OpenError> {
        self.open_with(id, true).await
    }

    async fn open_with(&self, id: &HostId, again: bool) -> Result<Opened, OpenError> {
        let (drawn, mut confirm) = mpsc::unbounded_channel();
        let screen = Arc::new(Screen {
            text: Mutex::default(),
            total: watch::Sender::new(0),
            drawn,
            refused: watch::Sender::new(false),
            end: watch::Sender::new(None),
        });
        let size = TerminalSize::new(97, 31);
        let sink = Arc::clone(&screen) as _;
        let id = if again {
            self.sessions.reopen(id, size, sink).await?
        } else {
            self.sessions.open(id, size, sink).await?
        };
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
    pub async fn open(&self, id: &HostId) -> Result<Opened, OpenError> {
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

    pub async fn wait_os(&self, id: &HostId, expected: Os) {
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
    pub async fn send(&self, text: &str) {
        self.app
            .write(self.id, text.as_bytes().to_vec())
            .await
            .unwrap();
    }

    pub async fn wait_for(&self, text: &str) {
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

    pub fn ended(&self) -> bool {
        self.screen.end.borrow().is_some()
    }

    pub async fn wait_end(&self) -> EndReason {
        let mut end = self.screen.end.subscribe();
        let wait = end.wait_for(Option::is_some);
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    }
}
