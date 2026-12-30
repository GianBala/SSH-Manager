#![allow(clippy::unwrap_used)]

use async_trait::async_trait;
use tokio::sync::mpsc;

use super::*;
use crate::ports::Shell;
use sshm_domain::secret::Secret;

fn server_key(fingerprint: &str) -> ServerKey {
    ServerKey {
        algorithm: "ssh-ed25519".into(),
        fingerprint: fingerprint.into(),
        encoded: format!("ssh-ed25519 {fingerprint}"),
    }
}

#[derive(Default)]
struct MemoryKeys(Mutex<HashMap<Endpoint, Vec<ServerKey>>>);

impl ServerKeyStore for MemoryKeys {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError> {
        Ok(lock(&self.0).get(endpoint).cloned().unwrap_or_default())
    }
    fn trust(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError> {
        lock(&self.0)
            .entry(endpoint.clone())
            .or_default()
            .push(key.clone());
        Ok(())
    }
}

/// Servidor falso: apresenta uma chave e entrega os eventos que o teste enviar.
struct FakeServer {
    key: ServerKey,
    events: Mutex<Option<mpsc::UnboundedReceiver<ShellEvent>>>,
    written: Arc<Mutex<Vec<u8>>>,
    logins: Arc<Mutex<u32>>,
}

#[async_trait]
impl SshConnector for FakeServer {
    async fn connect(
        &self,
        _: &Target,
        _: &Credential,
        _: &[String],
        gate: IdentityGate,
    ) -> Result<Box<dyn SshConnection>, ConnectError> {
        if !gate(&self.key) {
            return Err(ConnectError::IdentityRejected);
        }
        *lock(&self.logins) += 1;
        Ok(Box::new(FakeConnection {
            events: Mutex::new(lock(&self.events).take()),
            written: Arc::clone(&self.written),
        }))
    }
}

struct FakeConnection {
    events: Mutex<Option<mpsc::UnboundedReceiver<ShellEvent>>>,
    written: Arc<Mutex<Vec<u8>>>,
}

#[async_trait]
impl SshConnection for FakeConnection {
    async fn open_shell(&self, _: TerminalSize) -> Result<Shell, ConnectError> {
        Ok(Shell {
            input: Box::new(FakeInput(Arc::clone(&self.written))),
            output: Box::new(FakeOutput(lock(&self.events).take().unwrap())),
        })
    }
    async fn disconnect(&self) {}
}

struct FakeInput(Arc<Mutex<Vec<u8>>>);

#[async_trait]
impl ShellInput for FakeInput {
    async fn write(&self, data: Vec<u8>) -> Result<(), SessionClosed> {
        lock(&self.0).extend(data);
        Ok(())
    }
    async fn resize(&self, _: TerminalSize) -> Result<(), SessionClosed> {
        Ok(())
    }
}

struct FakeOutput(mpsc::UnboundedReceiver<ShellEvent>);

#[async_trait]
impl ShellOutput for FakeOutput {
    async fn next(&mut self) -> Option<ShellEvent> {
        self.0.recv().await
    }
}

#[derive(Default)]
struct Screen {
    bytes: Mutex<Vec<u8>>,
    messages: Mutex<u32>,
    end: watch::Sender<Option<EndReason>>,
}

impl TerminalSink for Screen {
    fn output(&self, data: Vec<u8>) {
        lock(&self.bytes).extend(data);
        *lock(&self.messages) += 1;
    }
    fn ended(&self, reason: EndReason) {
        self.end.send_replace(Some(reason));
    }
}

struct Setup {
    sessions: TerminalSessions,
    keys: Arc<MemoryKeys>,
    server: mpsc::UnboundedSender<ShellEvent>,
    written: Arc<Mutex<Vec<u8>>>,
    logins: Arc<Mutex<u32>>,
    screen: Arc<Screen>,
}

fn setup() -> Setup {
    let (server, events) = mpsc::unbounded_channel();
    let (written, logins) = (Arc::default(), Arc::default());
    let keys = Arc::new(MemoryKeys::default());
    let connector = FakeServer {
        key: server_key("SHA256:real"),
        events: Mutex::new(Some(events)),
        written: Arc::clone(&written),
        logins: Arc::clone(&logins),
    };
    Setup {
        sessions: TerminalSessions::new(Arc::new(connector), Arc::clone(&keys) as _),
        keys,
        server,
        written,
        logins,
        screen: Arc::default(),
    }
}

fn target() -> Target {
    Target::new("servidor", 22, "deploy").unwrap()
}

impl Setup {
    async fn open(&self) -> Result<SessionId, OpenError> {
        let password = Credential::Password(Secret::new("x"));
        let size = TerminalSize::new(80, 24);
        self.sessions
            .open(&target(), &password, size, Arc::clone(&self.screen) as _)
            .await
    }

    fn trusted(self) -> Self {
        self.keys
            .trust(target().endpoint(), &server_key("SHA256:real"))
            .unwrap();
        self
    }

    async fn wait_end(&self) -> EndReason {
        let mut end = self.screen.end.subscribe();
        end.wait_for(Option::is_some).await.unwrap().unwrap()
    }
}

/// Dá às tarefas em segundo plano a chance de processar o que está pronto.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(30)).await;
}

#[tokio::test]
async fn unknown_server_needs_confirmation_before_any_login() {
    let s = setup();
    let error = s.open().await.unwrap_err();
    assert!(
        matches!(error, OpenError::UnknownServer { ref presented } if presented.fingerprint == "SHA256:real")
    );
    assert_eq!(
        *lock(&s.logins),
        0,
        "nenhuma credencial pode sair antes da confirmação"
    );

    s.sessions
        .trust(target().endpoint(), "SHA256:real")
        .unwrap();
    s.open().await.unwrap();
    assert_eq!(*lock(&s.logins), 1);
}

#[tokio::test]
async fn trust_only_accepts_the_key_the_server_presented() {
    let s = setup();
    let endpoint = target().endpoint().clone();
    assert!(matches!(
        s.sessions.trust(&endpoint, "SHA256:real"),
        Err(TrustError::NotPresented)
    ));
    s.open().await.unwrap_err();
    assert!(matches!(
        s.sessions.trust(&endpoint, "SHA256:outra"),
        Err(TrustError::NotPresented)
    ));
    assert!(s.keys.recorded(&endpoint).unwrap().is_empty());
}

#[tokio::test]
async fn changed_server_is_blocked_and_cannot_be_trusted_as_new() {
    let s = setup();
    let endpoint = target().endpoint().clone();
    s.keys
        .trust(&endpoint, &server_key("SHA256:antiga"))
        .unwrap();
    assert!(matches!(
        s.open().await,
        Err(OpenError::ServerChanged { .. })
    ));
    assert_eq!(*lock(&s.logins), 0);
    assert!(s.sessions.trust(&endpoint, "SHA256:real").is_err());
}

#[tokio::test]
async fn output_and_input_flow_and_exit_is_reported() {
    let s = setup().trusted();
    let id = s.open().await.unwrap();
    s.sessions.write(id, b"ls\n".to_vec()).await.unwrap();
    assert_eq!(*lock(&s.written), b"ls\n");
    s.server.send(ShellEvent::Data(b"ola".to_vec())).unwrap();
    s.server.send(ShellEvent::Exit(3)).unwrap();
    drop(s.server.clone());
    let Setup {
        sessions,
        server,
        screen,
        ..
    } = s;
    drop(server);
    let mut end = screen.end.subscribe();
    assert_eq!(
        *end.wait_for(Option::is_some).await.unwrap(),
        Some(EndReason::Exited(3))
    );
    assert_eq!(*lock(&screen.bytes), b"ola");
    assert!(sessions.write(id, vec![1]).await.is_err());
}

#[tokio::test]
async fn dropped_connection_is_reported_as_lost() {
    let mut s = setup().trusted();
    s.open().await.unwrap();
    s.server = mpsc::unbounded_channel().0;
    assert_eq!(s.wait_end().await, EndReason::Lost);
}

#[tokio::test]
async fn pauses_when_the_screen_falls_behind_and_loses_nothing() {
    let s = setup().trusted();
    let id = s.open().await.unwrap();
    let block = vec![b'x'; 32 * 1024];
    let total = 100 * block.len();
    for _ in 0..100 {
        s.server.send(ShellEvent::Data(block.clone())).unwrap();
    }
    settle().await;
    let held = lock(&s.screen.bytes).len();
    assert!(
        held < HIGH_WATERMARK + MAX_CHUNK + block.len(),
        "enviou {held} bytes sem confirmação"
    );

    let mut confirmed = 0;
    while confirmed < total {
        let shown = lock(&s.screen.bytes).len();
        assert!(shown > confirmed, "parou em {shown} de {total}");
        s.sessions.acknowledge(id, shown - confirmed);
        confirmed = shown;
        settle().await;
    }
    assert_eq!(lock(&s.screen.bytes).len(), total);
}

#[tokio::test]
async fn small_pieces_already_available_are_grouped() {
    let s = setup().trusted();
    for _ in 0..1000 {
        s.server.send(ShellEvent::Data(vec![b'a'; 10])).unwrap();
    }
    s.open().await.unwrap();
    settle().await;
    assert_eq!(lock(&s.screen.bytes).len(), 10_000);
    assert!(
        *lock(&s.screen.messages) < 20,
        "mensagens: {}",
        lock(&s.screen.messages)
    );
}

#[tokio::test]
async fn closed_session_stops_accepting_input() {
    let s = setup().trusted();
    let id = s.open().await.unwrap();
    s.sessions.close(id).await;
    assert!(s.sessions.write(id, vec![1]).await.is_err());
    s.sessions.close(id).await;
}
