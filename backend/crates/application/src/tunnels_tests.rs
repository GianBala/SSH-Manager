#![allow(clippy::unwrap_used)]
use std::sync::atomic::AtomicBool;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;

use super::*;
use crate::fakes::{MemoryTunnels, World};
use crate::ports::{NoLocalService, SecretVault};

/// Uma porta só, que pode estar ocupada; o teste faz o papel do programa que liga nela.
struct FakePorts {
    busy: Arc<AtomicBool>,
    clients: Mutex<Option<mpsc::UnboundedReceiver<DuplexStream>>>,
    /// Um serviço deste computador, que devolve o que recebe.
    service: Arc<AtomicBool>,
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
    async fn connect(&self, port: u16) -> Result<Box<dyn Stream>, NoLocalService> {
        if !self.service.load(Ordering::Relaxed) {
            return Err(NoLocalService(port));
        }
        let (near, far) = tokio::io::duplex(1024);
        tokio::spawn(async move {
            let (mut input, mut output) = tokio::io::split(far);
            let _ = tokio::io::copy(&mut input, &mut output).await;
        });
        Ok(Box::new(near))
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
    service: Arc<AtomicBool>,
    id: TunnelId,
}

impl Scene {
    fn new(world: World, port: u16) -> Self {
        let busy = Arc::new(AtomicBool::new(false));
        let service = Arc::new(AtomicBool::new(true));
        let (clients, receiver) = mpsc::unbounded_channel();
        let tunnels = Tunnels::new(
            Arc::clone(&world.connections),
            Arc::new(MemoryTunnels::default()),
            Arc::new(FakePorts {
                busy: Arc::clone(&busy),
                clients: Mutex::new(Some(receiver)),
                service: Arc::clone(&service),
            }),
            Arc::clone(&world.user) as _,
        );
        let id = tunnels.create(Self::rule(&world, port)).unwrap().id;
        Self {
            world,
            tunnels,
            busy,
            clients,
            service,
            id,
        }
    }

    fn rule(world: &World, port: u16) -> TunnelDraft {
        TunnelDraft {
            name: "Banco".into(),
            local_port: 5433,
            host: world.host.clone(),
            way: Way::Local {
                destination: format!("localhost:{port}").parse().unwrap(),
            },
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
    scene.tunnels.start(&scene.id, false).await.unwrap();
    // Ligar de novo não abre outro.
    scene.tunnels.start(&scene.id, false).await.unwrap();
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
    let error = scene.tunnels.start(&scene.id, false).await.unwrap_err();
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
    let error = scene.tunnels.start(&scene.id, false).await.unwrap_err();
    assert!(matches!(
        error,
        TunnelsError::Open(OpenError::UnknownServer { .. })
    ));
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test]
async fn an_unreachable_destination_is_shown_and_the_tunnel_stays() {
    let scene = Scene::new(World::ready(), 9999);
    scene.tunnels.start(&scene.id, false).await.unwrap();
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
    let error = scene.tunnels.start(&scene.id, false).await.unwrap_err();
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
    scene.tunnels.start(&scene.id, false).await.unwrap();
    let status = scene.status();
    assert_eq!((status.state, status.error), (TunnelState::Open, None));
    // A conferência que ficou esperando termina junto com o túnel.
    scene.tunnels.stop(&scene.id).await;
    assert!(!scene.busy.load(Ordering::Relaxed));
}

impl Scene {
    /// Um túnel aberto cuja conexão caiu, com o servidor fora do ar.
    async fn dropped() -> Self {
        let scene = Self::new(World::ready(), 5432);
        scene.tunnels.start(&scene.id, false).await.unwrap();
        scene
            .world
            .server
            .unreachable
            .store(true, Ordering::Relaxed);
        scene.world.server.down.store(true, Ordering::Relaxed);
        scene.until(|s| s.state == TunnelState::Reconnecting).await;
        scene
    }

    fn server_returns(&self) {
        self.world.server.down.store(false, Ordering::Relaxed);
        self.world
            .server
            .unreachable
            .store(false, Ordering::Relaxed);
    }
}

#[tokio::test(start_paused = true)]
async fn a_dropped_tunnel_comes_back_with_the_same_port() {
    let scene = Scene::dropped().await;
    let status = scene.status();
    assert_eq!(status.since, None);
    assert_eq!(
        status.error.as_deref(),
        Some("a conexão com o servidor caiu")
    );
    // A porta continua reservada, e quem tenta usá-la é dispensado na hora.
    assert!(scene.busy.load(Ordering::Relaxed));
    let mut answer = [0; 8];
    assert_eq!(scene.client().read(&mut answer).await.unwrap(), 0);

    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(scene.status().state, TunnelState::Reconnecting);
    scene.server_returns();
    tokio::time::sleep(Duration::from_secs(60)).await;
    let status = scene.status();
    assert_eq!((status.state, status.error), (TunnelState::Open, None));
    let mut client = scene.client();
    client.write_all(b"de volta").await.unwrap();
    client.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"de volta");
    assert!(scene.world.user.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn starting_again_skips_the_wait() {
    let scene = Scene::dropped().await;
    tokio::time::sleep(Duration::from_secs(50)).await;
    // A próxima tentativa só viria perto dos 108 segundos.
    scene.server_returns();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(scene.status().state, TunnelState::Reconnecting);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(scene.status().state, TunnelState::Open);
}

#[tokio::test(start_paused = true)]
async fn a_tunnel_stopped_on_purpose_stays_stopped() {
    let scene = Scene::dropped().await;
    scene.tunnels.stop(&scene.id).await;
    assert!(!scene.busy.load(Ordering::Relaxed));
    scene.server_returns();
    tokio::time::sleep(Duration::from_secs(3600)).await;
    let status = scene.status();
    assert_eq!((status.state, status.error), (TunnelState::Stopped, None));
    assert_eq!(scene.world.logins(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_server_that_says_goodbye_is_not_insisted_on() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    scene.world.server.dismissed.store(true, Ordering::Relaxed);
    scene.world.server.down.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(600)).await;
    let last = scene.world.user.tunnels().pop().unwrap();
    assert_eq!(last.state, TunnelState::Stopped);
    assert_eq!(last.error.as_deref(), Some("o servidor encerrou a conexão"));
    assert_eq!(scene.world.logins(), 1);
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test(start_paused = true)]
async fn a_tunnel_ended_from_the_server_stays_ended() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    // A conexão continua de pé: só o sinal terminou.
    scene.world.server.remote.ended.notify_one();
    tokio::time::sleep(Duration::from_secs(600)).await;
    let last = scene.world.user.tunnels().pop().unwrap();
    assert_eq!(last.state, TunnelState::Stopped);
    assert_eq!(last.error.as_deref(), Some("o servidor encerrou a conexão"));
    assert_eq!(scene.world.logins(), 1);
    assert!(!scene.busy.load(Ordering::Relaxed));

    // E pode ser ligado de novo.
    scene.tunnels.start(&scene.id, false).await.unwrap();
    assert_eq!(scene.status().state, TunnelState::Open);
}

#[tokio::test(start_paused = true)]
async fn a_server_without_the_mark_keeps_the_tunnel() {
    let scene = Scene::new(World::ready(), 5432);
    let remote = &scene.world.server.remote;
    remote.unmarkable.store(true, Ordering::Relaxed);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(scene.status().state, TunnelState::Open);
    assert_eq!(scene.world.logins(), 1);
    let mut client = scene.client();
    client.write_all(b"oi").await.unwrap();
    let mut answer = [0; 2];
    client.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"oi");
}

#[tokio::test(start_paused = true)]
async fn what_only_the_user_can_solve_ends_the_attempts() {
    // A senha foi trocada, foi esquecida, ou outra máquina responde no lugar do servidor.
    type Change = fn(&World);
    let cases: [(Change, &str); 3] = [
        (
            |w| w.save_password("antiga"),
            "para entrar de novo, é preciso digitar a senha ou o código",
        ),
        (
            |w| w.vault.delete(&w.password_id()).unwrap(),
            "para entrar de novo, é preciso digitar a senha ou o código",
        ),
        (
            |w| *lock(&w.server.key) = crate::fakes::server_key("SHA256:outra"),
            "a identidade deste servidor mudou",
        ),
    ];
    for (change, reason) in cases {
        let scene = Scene::dropped().await;
        change(&scene.world);
        scene.server_returns();
        tokio::time::sleep(Duration::from_secs(600)).await;
        let last = scene.world.user.tunnels().pop().unwrap();
        assert_eq!(last.state, TunnelState::Stopped);
        assert_eq!(last.error.as_deref(), Some(reason));
        assert!(scene.world.user.asked().is_empty());
        assert_eq!(scene.world.logins(), 1);
        assert!(!scene.busy.load(Ordering::Relaxed));
    }
}

#[tokio::test(start_paused = true)]
async fn a_server_that_never_returns_is_given_up() {
    let scene = Scene::dropped().await;
    tokio::time::sleep(Duration::from_secs(3600)).await;
    let last = scene.world.user.tunnels().pop().unwrap();
    assert_eq!(last.state, TunnelState::Stopped);
    assert_eq!(
        last.error.as_deref(),
        Some("a conexão com o servidor caiu: não foi possível alcançar o servidor: ninguém")
    );
    assert!(!scene.busy.load(Ordering::Relaxed));
}

#[tokio::test(start_paused = true)]
async fn a_server_that_drops_everyone_is_tried_less_and_less() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    // Aceita cada conexão e a derruba em seguida.
    scene.world.server.down.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(300)).await;
    let logins = scene.world.logins();
    assert!((5..=12).contains(&logins), "{logins} conexões em 5 minutos");
}

#[tokio::test]
async fn changing_or_removing_the_rule_stops_it() {
    let scene = Scene::new(World::ready(), 5432);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    let rule = Scene::rule(&scene.world, 80);
    scene.tunnels.update(&scene.id, rule).await.unwrap();
    assert_eq!(scene.status().state, TunnelState::Stopped);

    scene.tunnels.start(&scene.id, false).await.unwrap();
    scene.tunnels.remove(&scene.id).await.unwrap();
    assert!(!scene.busy.load(Ordering::Relaxed));
    scene.tunnels.restore(&scene.id).unwrap();
    assert_eq!(scene.status().state, TunnelState::Stopped);
}

impl Scene {
    /// Um túnel reverso da porta 8080 do servidor para a 3000 daqui, com o aviso já lido.
    fn reverse() -> Self {
        let mut scene = Self::new(World::ready(), 5432);
        let rule = TunnelDraft {
            name: "Site".into(),
            local_port: 3000,
            way: Way::Reverse { server_port: 8080 },
            ..Self::rule(&scene.world, 5432)
        };
        scene.id = scene.tunnels.create(rule).unwrap().id;
        scene.tunnels.acknowledge(&scene.id).unwrap();
        scene
    }

    fn reverse_status(&self) -> TunnelStatus {
        self.tunnels.list().unwrap().remove(1).1
    }

    /// Alguém liga na porta do servidor.
    fn visitor(&self) -> DuplexStream {
        let (near, far) = tokio::io::duplex(1024);
        let arrivals = lock(&self.world.server.remote.arrivals);
        arrivals.as_ref().unwrap().send(far).unwrap();
        near
    }

    fn remote(&self) -> &crate::fakes::RemotePorts {
        &self.world.server.remote
    }
}

#[tokio::test(start_paused = true)]
async fn the_server_reaches_a_service_of_this_computer() {
    let scene = Scene::reverse();
    scene.tunnels.start(&scene.id, false).await.unwrap();
    let status = scene.reverse_status();
    assert_eq!(
        (status.state, status.reach, status.links),
        (TunnelState::Open, Some(Reach::ServerOnly), 0)
    );
    // Nenhuma porta deste computador é aberta.
    assert!(!scene.busy.load(Ordering::Relaxed));

    let mut visitor = scene.visitor();
    visitor.write_all(b"pagina").await.unwrap();
    let mut answer = [0; 6];
    visitor.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"pagina");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(scene.reverse_status().links, 1);
    drop(visitor);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(scene.reverse_status().links, 0);

    let mut visitor = scene.visitor();
    scene.tunnels.stop(&scene.id).await;
    assert_eq!(visitor.read(&mut answer).await.unwrap(), 0);
    let status = scene.reverse_status();
    assert_eq!((status.state, status.reach), (TunnelState::Stopped, None));
}

#[tokio::test]
async fn a_reverse_tunnel_waits_for_the_warning_to_be_read() {
    let scene = Scene::reverse();
    let rule = scene.tunnels.list().unwrap().remove(1).0.details;
    // Mudar o túnel muda o que fica exposto.
    scene.tunnels.update(&scene.id, rule).await.unwrap();
    let error = scene.tunnels.start(&scene.id, false).await.unwrap_err();
    assert!(matches!(error, TunnelsError::Unacknowledged));
    assert_eq!(scene.world.logins(), 0);
    scene.tunnels.acknowledge(&scene.id).unwrap();
    scene.tunnels.start(&scene.id, false).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_port_exposed_to_the_network_needs_consent() {
    let scene = Scene::reverse();
    scene.remote().exposed.store(true, Ordering::Relaxed);
    let error = scene.tunnels.start(&scene.id, false).await.unwrap_err();
    assert!(matches!(error, TunnelsError::Exposed));
    assert_eq!(scene.reverse_status().state, TunnelState::Stopped);

    scene.tunnels.start(&scene.id, true).await.unwrap();
    assert_eq!(scene.reverse_status().reach, Some(Reach::Network));
    // O consentimento vale para esta abertura, inclusive depois de uma queda, e não para a próxima.
    scene.world.server.down.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    scene.world.server.down.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(scene.reverse_status().reach, Some(Reach::Network));
    scene.tunnels.stop(&scene.id).await;
    assert!(scene.tunnels.start(&scene.id, false).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_port_that_becomes_exposed_after_a_drop_is_closed() {
    let scene = Scene::reverse();
    scene.tunnels.start(&scene.id, false).await.unwrap();
    scene.remote().exposed.store(true, Ordering::Relaxed);
    scene.world.server.down.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    scene.world.server.down.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(60)).await;
    let last = scene.world.user.tunnels().pop().unwrap();
    assert_eq!(last.state, TunnelState::Stopped);
    assert_eq!(
        last.error.as_deref(),
        Some("o servidor abriu a porta para outros aparelhos, e não só para ele")
    );
}

#[tokio::test]
async fn a_reach_that_cannot_be_checked_is_said() {
    let scene = Scene::reverse();
    scene.remote().unverifiable.store(true, Ordering::Relaxed);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    assert_eq!(scene.reverse_status().reach, Some(Reach::Unknown));
}

#[tokio::test]
async fn a_refused_server_port_is_explained() {
    type Change = fn(&crate::fakes::RemotePorts);
    let refuse: Change = |r| r.refused.store(true, Ordering::Relaxed);
    let occupy: Change = |r| r.busy.store(true, Ordering::Relaxed);
    let cases = [
        (occupy, 8080, "a porta 8080 já está em uso no servidor"),
        (
            refuse,
            80,
            "o servidor recusou a porta 80; abaixo de 1024, só o administrador dele pode abrir",
        ),
        (
            refuse,
            8080,
            "o servidor recusou a porta 8080: ele não permite túneis reversos, ou ela já está em uso",
        ),
    ];
    for (change, server_port, reason) in cases {
        let scene = Scene::reverse();
        change(scene.remote());
        let rule = TunnelDraft {
            way: Way::Reverse { server_port },
            ..scene.tunnels.list().unwrap().remove(1).0.details
        };
        scene.tunnels.update(&scene.id, rule).await.unwrap();
        scene.tunnels.acknowledge(&scene.id).unwrap();
        let error = scene.tunnels.start(&scene.id, false).await.unwrap_err();
        assert_eq!(error.to_string(), reason);
        assert_eq!(scene.reverse_status().state, TunnelState::Stopped);
    }
}

#[tokio::test(start_paused = true)]
async fn a_server_port_still_held_by_the_lost_connection_is_waited_for() {
    let scene = Scene::reverse();
    scene.tunnels.start(&scene.id, false).await.unwrap();
    scene.remote().busy.store(true, Ordering::Relaxed);
    scene.world.server.down.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    scene.world.server.down.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(120)).await;
    let status = scene.reverse_status();
    assert_eq!(
        (status.state, status.reach, status.links),
        (TunnelState::Reconnecting, None, 0)
    );
    scene.remote().busy.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(61)).await;
    assert_eq!(scene.reverse_status().state, TunnelState::Open);

    // Desligado de propósito durante a espera, continua desligado.
    scene.remote().busy.store(true, Ordering::Relaxed);
    scene.world.server.down.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    scene.tunnels.stop(&scene.id).await;
    scene.world.server.down.store(false, Ordering::Relaxed);
    scene.remote().busy.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(scene.reverse_status().state, TunnelState::Stopped);
}

#[tokio::test(start_paused = true)]
async fn a_service_that_is_off_is_shown_until_it_answers() {
    let scene = Scene::reverse();
    scene.service.store(false, Ordering::Relaxed);
    scene.tunnels.start(&scene.id, false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let status = scene.reverse_status();
    assert_eq!(status.state, TunnelState::Open);
    assert_eq!(
        status.error.as_deref(),
        Some("nada responde na porta 3000 deste computador")
    );
    let mut answer = [0; 6];
    assert_eq!(scene.visitor().read(&mut answer).await.unwrap(), 0);

    scene.service.store(true, Ordering::Relaxed);
    let mut visitor = scene.visitor();
    visitor.write_all(b"pagina").await.unwrap();
    visitor.read_exact(&mut answer).await.unwrap();
    assert_eq!(scene.reverse_status().error, None);
}
