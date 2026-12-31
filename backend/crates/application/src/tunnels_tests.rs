#![allow(clippy::unwrap_used)]
use std::sync::atomic::AtomicBool;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;

use super::*;
use crate::fakes::{MemoryTunnels, World};

/// Uma porta só, que pode estar ocupada; o teste faz o papel do programa que liga nela.
struct FakePorts {
    busy: Arc<AtomicBool>,
    clients: Mutex<Option<mpsc::UnboundedReceiver<DuplexStream>>>,
}

struct FakeListener {
    busy: Arc<AtomicBool>,
    clients: mpsc::UnboundedReceiver<DuplexStream>,
}

impl Drop for FakeListener {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::Relaxed);
    }
}

#[async_trait]
impl LocalPorts for FakePorts {
    async fn listen(&self, port: u16) -> Result<Box<dyn PortListener>, LocalPortError> {
        if self.busy.swap(true, Ordering::Relaxed) {
            return Err(LocalPortError::InUse(port));
        }
        let clients = lock(&self.clients).take();
        let clients = clients.unwrap_or_else(|| mpsc::unbounded_channel().1);
        Ok(Box::new(FakeListener {
            busy: Arc::clone(&self.busy),
            clients,
        }))
    }
}

#[async_trait]
impl PortListener for FakeListener {
    async fn accept(&mut self) -> Box<dyn Stream> {
        match self.clients.recv().await {
            Some(client) => Box::new(client),
            None => std::future::pending().await,
        }
    }
}

struct Scene {
    world: World,
    tunnels: Tunnels,
    busy: Arc<AtomicBool>,
    clients: mpsc::UnboundedSender<DuplexStream>,
    id: TunnelId,
}

impl Scene {
    fn new(world: World, port: u16) -> Self {
        let busy = Arc::new(AtomicBool::new(false));
        let (clients, receiver) = mpsc::unbounded_channel();
        let tunnels = Tunnels::new(
            Arc::clone(&world.connections),
            Arc::new(MemoryTunnels::default()),
            Arc::new(FakePorts {
                busy: Arc::clone(&busy),
                clients: Mutex::new(Some(receiver)),
            }),
            Arc::clone(&world.user) as _,
        );
        let id = tunnels.create(Self::rule(&world, port)).unwrap().id;
        Self {
            world,
            tunnels,
            busy,
            clients,
            id,
        }
    }

    fn rule(world: &World, port: u16) -> TunnelDraft {
        TunnelDraft {
            name: "Banco".into(),
            local_port: 5433,
            host: world.host.clone(),
            destination: format!("localhost:{port}").parse().unwrap(),
        }
    }

    fn client(&self) -> DuplexStream {
        let (near, far) = tokio::io::duplex(1024);
        self.clients.send(far).unwrap();
        near
    }

    fn status(&self) -> TunnelStatus {
        self.tunnels.list().unwrap().remove(0).1
    }

    async fn until(&self, done: impl Fn(&TunnelStatus) -> bool) -> TunnelStatus {
        for _ in 0..300 {
            if done(&self.status()) {
                return self.status();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("ficou em {:?}", self.status());
    }

    fn states(&self) -> Vec<TunnelState> {
        self.world.user.tunnels().iter().map(|t| t.state).collect()
    }
}

#[tokio::test]
async fn carries_data_both_ways_until_stopped() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id).await.unwrap();
    // Ligar de novo não abre outro.
    scene.tunnels.start(&scene.id).await.unwrap();
    assert_eq!(scene.world.logins(), 1);
    assert!(scene.status().since.is_some());

    let mut client = scene.client();
    client.write_all(b"consulta").await.unwrap();
    let mut answer = [0; 8];
    client.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"consulta");

    scene.tunnels.stop(&scene.id).await;
    // Ao terminar de parar, a porta já está livre e quem estava ligado foi solto.
    assert!(!scene.busy.load(Ordering::Relaxed));
    assert_eq!(client.read(&mut answer).await.unwrap(), 0);
    use TunnelState::{Open, Starting, Stopped};
    assert_eq!(scene.states(), [Starting, Open, Stopped]);
}

#[tokio::test]
async fn a_busy_port_is_reported_without_connecting() {
    let scene = Scene::new(World::ready(), 5432);
    scene.busy.store(true, Ordering::Relaxed);
    let error = scene.tunnels.start(&scene.id).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "a porta 5433 já está em uso neste computador"
    );
    assert_eq!(scene.world.logins(), 0);
    assert_eq!(scene.status().state, TunnelState::Stopped);
}

#[tokio::test]
async fn an_unknown_server_does_not_hold_the_port() {
    let scene = Scene::new(World::new(), 5432);
    let error = scene.tunnels.start(&scene.id).await.unwrap_err();
    assert!(matches!(
        error,
        TunnelsError::Open(OpenError::UnknownServer { .. })
    ));
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test]
async fn an_unreachable_destination_is_shown_and_the_tunnel_stays() {
    let scene = Scene::new(World::ready(), 9999);
    scene.tunnels.start(&scene.id).await.unwrap();
    // O aviso já aparece ao ligar, antes de algum programa usar o túnel.
    let status = scene.status();
    assert_eq!(status.state, TunnelState::Open);
    assert_eq!(
        status.error.unwrap(),
        "localhost:9999: o servidor não conseguiu alcançar o destino"
    );
}

#[tokio::test]
async fn a_forbidden_destination_does_not_open() {
    let scene = Scene::new(World::ready(), 22);
    let error = scene.tunnels.start(&scene.id).await.unwrap_err();
    let reason = "localhost:22: o servidor não permite esse túnel";
    assert_eq!(error.to_string(), reason);
    use TunnelState::{Starting, Stopped};
    assert_eq!(scene.states(), [Starting, Stopped]);
    let last = scene.world.user.tunnels().pop().unwrap();
    assert_eq!(last.error.as_deref(), Some(reason));
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test]
async fn a_silent_destination_does_not_hold_the_tunnel() {
    let scene = Scene::new(World::ready(), 1);
    scene.tunnels.start(&scene.id).await.unwrap();
    let status = scene.status();
    assert_eq!((status.state, status.error), (TunnelState::Open, None));
    // A conferência que ficou esperando termina junto com o túnel.
    scene.tunnels.stop(&scene.id).await;
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test]
async fn a_lost_connection_ends_the_tunnel() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id).await.unwrap();
    scene.world.server.down.store(true, Ordering::Relaxed);
    scene.until(|s| s.state == TunnelState::Stopped).await;
    let last = scene.world.user.tunnels().pop().unwrap();
    assert_eq!(last.error.as_deref(), Some("a conexão com o servidor caiu"));
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test]
async fn changing_or_removing_the_rule_stops_it() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id).await.unwrap();
    let rule = Scene::rule(&scene.world, 80);
    scene.tunnels.update(&scene.id, rule).await.unwrap();
    assert_eq!(scene.status().state, TunnelState::Stopped);

    scene.tunnels.start(&scene.id).await.unwrap();
    scene.tunnels.remove(&scene.id).await.unwrap();
    assert!(!scene.busy.load(Ordering::Relaxed));
    scene.tunnels.restore(&scene.id).unwrap();
    assert_eq!(scene.status().state, TunnelState::Stopped);
}
