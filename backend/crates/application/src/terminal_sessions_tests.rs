#![allow(clippy::unwrap_used)]

use tokio::sync::mpsc;

use super::*;
use crate::fakes::World;
use crate::ports::SecretVault;

#[derive(Default)]
struct Screen {
    bytes: Mutex<Vec<u8>>,
    messages: Mutex<u32>,
    refused: Mutex<bool>,
    end: watch::Sender<Option<EndReason>>,
}

impl TerminalSink for Screen {
    fn output(&self, data: Vec<u8>) {
        lock(&self.bytes).extend(data);
        *lock(&self.messages) += 1;
    }
    fn refused(&self) {
        *lock(&self.refused) = true;
    }
    fn ended(&self, reason: EndReason) {
        self.end.send_replace(Some(reason));
    }
}

struct Setup {
    world: World,
    sessions: TerminalSessions,
    screen: Arc<Screen>,
}

fn setup() -> Setup {
    let world = World::ready();
    let sessions = TerminalSessions::new(
        Arc::clone(&world.connections),
        Arc::new(Arc::clone(&world.server)),
        Arc::clone(&world.hosts) as _,
        Arc::clone(&world.user) as _,
    );
    Setup {
        world,
        sessions,
        screen: Arc::default(),
    }
}

impl Setup {
    async fn open(&self) -> SessionId {
        let size = TerminalSize::new(80, 24);
        let sink = Arc::clone(&self.screen) as _;
        self.sessions
            .open(&self.world.host, size, sink)
            .await
            .unwrap()
    }

    fn server(&self) -> &mpsc::UnboundedSender<ShellEvent> {
        self.world.events.as_ref().unwrap()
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
async fn output_and_input_flow_and_exit_is_reported() {
    let mut s = setup();
    let id = s.open().await;
    s.sessions.write(id, b"ls\n".to_vec()).await.unwrap();
    assert_eq!(*lock(&s.world.server.written), b"ls\n");
    s.server().send(ShellEvent::Data(b"ola".to_vec())).unwrap();
    s.server().send(ShellEvent::Exit(3)).unwrap();
    s.world.events = None;
    assert_eq!(s.wait_end().await, EndReason::Exited(3));
    assert_eq!(*lock(&s.screen.bytes), b"ola");
    assert!(s.sessions.write(id, vec![1]).await.is_err());
}

#[tokio::test]
async fn dropped_connection_is_reported_as_lost() {
    let mut s = setup();
    s.open().await;
    s.world.server.down.store(true, Ordering::Relaxed);
    s.world.events = None;
    assert_eq!(s.wait_end().await, EndReason::Lost);
}

#[tokio::test]
async fn a_session_the_server_ends_is_not_a_drop() {
    // O shell foi encerrado com a conexão de pé, ou o servidor avisou que a encerrava.
    for (down, dismissed) in [(false, false), (true, true)] {
        let mut s = setup();
        s.open().await;
        s.world.server.down.store(down, Ordering::Relaxed);
        s.world.server.dismissed.store(dismissed, Ordering::Relaxed);
        s.world.events = None;
        assert_eq!(s.wait_end().await, EndReason::Closed);
    }
}

#[tokio::test]
async fn reopening_asks_nothing() {
    let s = setup();
    let size = TerminalSize::new(80, 24);
    let reopen = || {
        s.sessions
            .reopen(&s.world.host, size, Arc::clone(&s.screen) as _)
    };
    s.world.server.unreachable.store(true, Ordering::Relaxed);
    assert!(reopen().await.unwrap_err().may_pass());
    s.world.server.unreachable.store(false, Ordering::Relaxed);
    let id = reopen().await.unwrap();
    s.sessions.write(id, b"ls\n".to_vec()).await.unwrap();
    assert!(s.world.user.asked().is_empty());
}

#[tokio::test]
async fn without_a_terminal_the_session_lasts_for_the_files() {
    for (events, wrote) in [
        // O servidor explica e encerra, encerra sem explicar, ou não diz nada e fica esperando.
        (
            vec![
                ShellEvent::Data(b"so arquivos".to_vec()),
                ShellEvent::Exit(1),
            ],
            "so arquivos",
        ),
        (vec![ShellEvent::Exit(0)], ""),
        (vec![], ""),
    ] {
        let mut s = setup();
        s.world.server.no_terminal.store(true, Ordering::Relaxed);
        *lock(&s.world.server.command_answer) = Some((0, "ID=alpine\n".into()));
        let ends = !events.is_empty();
        for event in events {
            s.server().send(event).unwrap();
        }
        let id = s.open().await;
        if ends {
            s.world.events = None;
        }
        settle().await;
        assert!(*lock(&s.screen.refused));
        assert_eq!(*lock(&s.screen.bytes), wrote.as_bytes());
        assert_eq!(*s.screen.end.borrow(), None);
        assert!(s.sessions.files(id).await.is_ok());
        // Nenhum comando extra: em uma chave de comando único, ele seria repetido.
        assert!(lock(&s.world.server.commands).is_empty());
        assert_eq!(s.world.saved_host().os, None);

        s.world.server.down.store(true, Ordering::Relaxed);
        s.world.events = None;
        assert_eq!(s.wait_end().await, EndReason::Lost);
        assert!(s.sessions.files(id).await.is_err());
    }
}

#[tokio::test]
async fn system_is_identified_on_the_first_connection_only() {
    let s = setup();
    *lock(&s.world.server.command_answer) = Some((0, "ID=alpine\n".into()));
    s.open().await;
    settle().await;
    let host = s.world.saved_host();
    assert_eq!((host.os, host.last_connected), (Some(Os::Alpine), Some(1)));

    let (_sender, events) = mpsc::unbounded_channel();
    *lock(&s.world.server.events) = Some(events);
    s.open().await;
    settle().await;
    assert_eq!(lock(&s.world.server.commands).len(), 1);
}

#[tokio::test]
async fn a_server_that_names_its_system_is_not_asked() {
    // Mesmo sem o terminal, e em um host que antes não foi identificado.
    let s = setup();
    s.world.server.no_terminal.store(true, Ordering::Relaxed);
    *lock(&s.world.server.software) = "SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13.14";
    s.world.mark_os(Os::Generic);
    s.open().await;
    settle().await;
    assert_eq!(s.world.saved_host().os, Some(Os::Ubuntu));
    assert!(lock(&s.world.server.commands).is_empty());
}

#[tokio::test]
async fn restricted_server_keeps_the_session_and_is_not_probed_again() {
    let s = setup();
    let id = s.open().await;
    settle().await;
    s.sessions.write(id, b"x".to_vec()).await.unwrap();
    assert_eq!(s.world.saved_host().os, Some(Os::Generic));
}

#[tokio::test]
async fn pauses_when_the_screen_falls_behind_and_loses_nothing() {
    let s = setup();
    let id = s.open().await;
    let block = vec![b'x'; 32 * 1024];
    let total = 100 * block.len();
    for _ in 0..100 {
        s.server().send(ShellEvent::Data(block.clone())).unwrap();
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
    let s = setup();
    for _ in 0..1000 {
        s.server().send(ShellEvent::Data(vec![b'a'; 10])).unwrap();
    }
    s.open().await;
    settle().await;
    assert_eq!(lock(&s.screen.bytes).len(), 10_000);
    assert!(
        *lock(&s.screen.messages) < 20,
        "mensagens: {}",
        lock(&s.screen.messages)
    );
}

#[tokio::test]
async fn local_terminal_works_like_a_session_and_ends_with_the_others() {
    let s = setup();
    let sink = Arc::clone(&s.screen) as _;
    let id = s
        .sessions
        .open_local(TerminalSize::new(80, 24), sink)
        .await
        .unwrap();
    s.sessions.write(id, b"dir".to_vec()).await.unwrap();
    s.server().send(ShellEvent::Data(b"ola".to_vec())).unwrap();
    settle().await;
    assert_eq!(*lock(&s.screen.bytes), b"ola");
    assert_eq!(
        (s.world.logins(), s.world.saved_host().last_connected),
        (0, None)
    );
    s.sessions.close_all().await;
    assert!(s.sessions.write(id, vec![1]).await.is_err());
}

#[tokio::test]
async fn closed_session_stops_accepting_input() {
    let s = setup();
    let id = s.open().await;
    s.sessions.close(id).await;
    assert!(s.sessions.write(id, vec![1]).await.is_err());
    s.sessions.close(id).await;
}

/// Sem terminal, nada é executado no servidor, e uma queda só é percebida no uso seguinte.
#[tokio::test]
async fn a_session_only_for_files_comes_back_without_asking() {
    let s = setup();
    *lock(&s.world.server.software) = "SSH-2.0-desconhecido";
    let id = s.sessions.open_files(&s.world.host).await.unwrap();
    assert!(s.sessions.files(id).await.is_ok());
    assert_eq!(s.world.logins(), 1);
    assert!(lock(&s.world.server.commands).is_empty());
    assert!(s.world.saved_host().last_connected.is_some());
    assert!(s.sessions.write(id, vec![1]).await.is_err());

    s.world.server.down.store(true, Ordering::Relaxed);
    assert!(s.sessions.files(id).await.is_ok());
    assert_eq!(s.world.logins(), 2);

    // Sem a senha guardada, só o usuário pode refazê-la.
    s.world.vault.delete(&s.world.password_id()).unwrap();
    let error = s.sessions.files(id).await.err().unwrap();
    assert!(matches!(error, FilesError::Open(OpenError::NeedsUser)));
    assert!(s.world.user.asked().is_empty());

    s.sessions.close(id).await;
    assert!(s.sessions.files(id).await.is_err());
}
