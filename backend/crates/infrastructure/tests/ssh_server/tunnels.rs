use std::sync::Arc;
use std::time::Duration;

use sshm_application::ports::{HostRepository, SshConnection};
use sshm_application::tunnels::{Reach, TunnelState, TunnelStatus, Tunnels, TunnelsError};
use sshm_domain::host::{HostAuth, HostId};
use sshm_domain::tunnel::{TunnelDraft, Way};
use sshm_infrastructure::local_ports::LoopbackPorts;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::app::{
    App, CLASSIC_ONLY, COMMON, NO_REVERSE, ONLY_REVERSE, OPENS_AS_ASKED, OPENS_TO_NETWORK, Opened,
};
use crate::files::limited;

async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

async fn scene(destination: &str) -> (App, Tunnels, HostId, String, u16) {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    app.open(&host).await.unwrap();
    let (tunnels, id, port) = tunnel(&app, &host, destination).await;
    tunnels.start(&id, false).await.unwrap();
    (app, tunnels, host, id, port)
}

fn tunnels_of(app: &App) -> Tunnels {
    Tunnels::new(
        Arc::clone(&app.connections),
        Arc::clone(&app.database) as _,
        Arc::new(LoopbackPorts),
        Arc::clone(&app.user) as _,
    )
}

async fn tunnel(app: &App, host: &HostId, destination: &str) -> (Tunnels, String, u16) {
    let tunnels = tunnels_of(app);
    let port = free_port().await;
    let rule = TunnelDraft {
        name: String::new(),
        local_port: port,
        host: host.clone(),
        way: Way::Local {
            destination: destination.parse().unwrap(),
        },
    };
    let id = tunnels.create(rule).unwrap().id;
    (tunnels, id, port)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_whole_session_passes_through_the_tunnel() {
    let (app, tunnels, _, id, port) = scene(&format!("localhost:{CLASSIC_ONLY}")).await;
    // Outra conexão SSH, que chega ao servidor por dentro do túnel.
    let inner = app.host_with_password(port).await;
    let terminal = app.open(&inner).await.unwrap();
    terminal
        .send("echo $((40+2)); echo $SSH_CONNECTION\n")
        .await;
    terminal.wait_for("42").await;
    terminal.wait_for(&format!(" {CLASSIC_ONLY}")).await;

    tunnels.stop(&id).await;
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    tunnels.start(&id, false).await.unwrap();
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_closed_destination_is_reported() {
    let (app, _tunnels, _, _, port) = scene("localhost:1").await;
    // Sem que nenhum programa precise tentar.
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    let mut status = app.user.tunnel.subscribe();
    let status = tokio::time::timeout(
        Duration::from_secs(5),
        status.wait_for(|s| s.as_ref().is_some_and(|s| s.error.is_some())),
    )
    .await
    .unwrap()
    .unwrap()
    .clone()
    .unwrap();
    assert_eq!(status.state, TunnelState::Open);
    assert_eq!(
        status.error.unwrap(),
        "localhost:1: o servidor não conseguiu alcançar o destino"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_tunnel_the_key_forbids_does_not_open() {
    let mark = format!("/tmp/tunel-{}", std::process::id());
    let command = format!(r#"restrict,command="echo x >> {mark}; wc -l {mark}""#);
    let list = r#"restrict,port-forwarding,permitopen="localhost:22",command="exit 1""#;
    for (name, options, destination, opens) in [
        ("tunel-comando", command.as_str(), "localhost:22", false),
        ("tunel-lista", list, "localhost:22", true),
        ("tunel-fora", list, "localhost:2200", false),
    ] {
        let (app, _session, _files) = limited(name, options).await;
        let hosts = HostRepository::list(app.database.as_ref()).unwrap();
        let host = hosts.iter().find(|h| h.details.auth != HostAuth::Password);
        let (tunnels, id, port) = tunnel(&app, &host.unwrap().id, destination).await;
        let started = tunnels.start(&id, false).await.map_err(|e| e.to_string());
        let reason = format!("{destination}: o servidor não permite esse túnel");
        assert_eq!(started, if opens { Ok(()) } else { Err(reason) }, "{name}");
        let connected = TcpStream::connect(("127.0.0.1", port)).await;
        assert_eq!(connected.is_ok(), opens, "{name}");
        if name == "tunel-comando" {
            // Só a sessão executou o comando; o túnel, não.
            let owner = app.host_with_password(COMMON).await;
            let owner = app.open(&owner).await.unwrap();
            owner.send(&format!("echo vezes $(wc -l < {mark})\n")).await;
            owner.wait_for("vezes 1").await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn only_ending_it_on_purpose_dismisses_the_mark() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    app.open(&host).await.unwrap();
    // `USR1` é como Este computador encerra um túnel. Um servidor sendo desligado manda os outros.
    for (signal, dismissed) in [("USR1", true), ("TERM", false), ("HUP", false)] {
        let (_, connection) = app.connections.connect(&host).await.unwrap();
        let connection = Arc::<dyn SshConnection>::from(connection);
        let marked = tokio::spawn({
            let connection = Arc::clone(&connection);
            async move { connection.mark_tunnel().await }
        });
        // Só o sinal desta conexão: os testes correm juntos.
        let end = format!("sleep 0.5; pkill -{signal} -P $PPID -f 'sshm-tunel$'; echo $?");
        let ended = connection.run(&end, b"").await.unwrap();
        assert_eq!(ended.stdout, b"0\n", "{signal}");
        let marked = tokio::time::timeout(Duration::from_secs(5), marked).await;
        assert_eq!(marked.unwrap().unwrap(), dismissed, "{signal}");
        assert!(!connection.is_closed());
        connection.disconnect().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn the_mark_leaves_with_the_connection() {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    app.open(&host).await.unwrap();
    let (_, connection) = app.connections.connect(&host).await.unwrap();
    let connection = Arc::<dyn SshConnection>::from(connection);
    let marked = tokio::spawn({
        let connection = Arc::clone(&connection);
        async move { connection.mark_tunnel().await }
    });
    let find = "sleep 0.5; pgrep -P $PPID -f 'sshm-tunel$'";
    let found = connection.run(find, b"").await.unwrap();
    let pid = String::from_utf8(found.stdout).unwrap();
    assert!(pid.trim().parse::<u32>().is_ok(), "{pid}");
    connection.disconnect().await;
    let marked = tokio::time::timeout(Duration::from_secs(5), marked).await;
    assert!(!marked.unwrap().unwrap());
    let (_, other) = app.connections.connect(&host).await.unwrap();
    let left = format!("sleep 0.5; kill -0 {} 2>&1 || echo saiu", pid.trim());
    let left = other.run(&left, b"").await.unwrap();
    assert!(left.stdout.ends_with(b"saiu\n"));
}

/// A rede entre o aplicativo e o servidor, que o teste pode cortar.
struct Network {
    port: u16,
    up: watch::Sender<bool>,
}

impl Network {
    /// Depois de um corte, o servidor leva `unaware` para perceber.
    async fn new(unaware: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let up = watch::Sender::new(true);
        let watcher = up.subscribe();
        tokio::spawn(async move {
            loop {
                let (mut near, _) = listener.accept().await.unwrap();
                let mut watcher = watcher.clone();
                if !*watcher.borrow_and_update() {
                    continue;
                }
                tokio::spawn(async move {
                    let mut far = TcpStream::connect(("127.0.0.1", COMMON)).await.unwrap();
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                        _ = watcher.wait_for(|up| !up) => {}
                    }
                    drop(near);
                    tokio::time::sleep(unaware).await;
                });
            }
        });
        Self { port, up }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_tunnel_survives_a_network_drop() {
    let app = App::new();
    let network = Network::new(Duration::ZERO).await;
    let host = app.host_with_password(network.port).await;
    app.open(&host).await.unwrap();
    let (tunnels, id, port) = tunnel(&app, &host, &format!("localhost:{CLASSIC_ONLY}")).await;
    tunnels.start(&id, false).await.unwrap();
    let inner = app.host_with_password(port).await;
    app.open(&inner).await.unwrap();

    let state = async |wanted: TunnelState| {
        let mut status = app.user.tunnel.subscribe();
        let reached = status.wait_for(|s| s.as_ref().is_some_and(|s| s.state == wanted));
        tokio::time::timeout(Duration::from_secs(15), reached)
            .await
            .unwrap_or_else(|_| panic!("não chegou a {wanted:?}"))
            .unwrap();
    };
    network.up.send_replace(false);
    state(TunnelState::Reconnecting).await;
    // A porta segue com o aplicativo, para nenhum outro programa a ocupar.
    assert!(TcpListener::bind(("127.0.0.1", port)).await.is_err());
    tokio::time::sleep(Duration::from_secs(2)).await;
    network.up.send_replace(true);
    state(TunnelState::Open).await;
    let terminal = app.open(&inner).await.unwrap();
    terminal.send("echo $((40+2))\n").await;
    terminal.wait_for("42").await;
    assert!(app.asked().is_empty());

    // Desligado de propósito durante uma queda, continua desligado.
    network.up.send_replace(false);
    state(TunnelState::Reconnecting).await;
    tunnels.stop(&id).await;
    network.up.send_replace(true);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(tunnels.list().unwrap()[0].1.state, TunnelState::Stopped);
    assert!(TcpListener::bind(("127.0.0.1", port)).await.is_ok());
}

/// Um túnel reverso para um serviço deste computador que responde `ola daqui` a quem ligar.
struct Reverse {
    app: App,
    tunnels: Tunnels,
    id: String,
    server_port: u16,
    server: Opened,
}

impl Reverse {
    /// O túnel passa por `through`, e o terminal que o observa, por `ssh`.
    async fn new(ssh: u16, through: u16, server_port: u16) -> Self {
        let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local_port = service.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = service.accept().await {
                // A conferência do aplicativo liga e solta.
                let _ = stream.write_all(b"ola daqui\n").await;
            }
        });
        let app = App::new();
        let host = app.host_with_password(through).await;
        app.open(&host).await.unwrap();
        let watcher = app.host_with_password(ssh).await;
        let server = app.open(&watcher).await.unwrap();
        let tunnels = tunnels_of(&app);
        let rule = TunnelDraft {
            name: String::new(),
            local_port,
            host,
            way: Way::Reverse { server_port },
        };
        let id = tunnels.create(rule).unwrap().id;
        tunnels.acknowledge(&id).unwrap();
        Self {
            app,
            tunnels,
            id,
            server_port,
            server,
        }
    }

    async fn start(&self, allow_network: bool) -> Result<(), TunnelsError> {
        self.tunnels.start(&self.id, allow_network).await
    }

    fn status(&self) -> TunnelStatus {
        self.tunnels.list().unwrap().remove(0).1
    }

    /// Liga na porta de dentro do servidor, por um endereço dele, e confere se o serviço responde.
    async fn answers(&self, address: &str, mark: &str) -> bool {
        let port = self.server_port;
        self.server
            .send(&format!(
                "(exec 3<>/dev/tcp/{address}/{port} && timeout 3 cat <&3) 2>/dev/null | grep -c daqui \
                 | sed 's/^/{mark}=/;s/$/;/'\n"
            ))
            .await;
        let seen = |answer: &str| {
            let text = self.server.screen.text.lock().unwrap();
            String::from_utf8_lossy(&text).contains(&format!("{mark}={answer};"))
        };
        for _ in 0..100 {
            if seen("1") || seen("0") {
                return seen("1");
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("o servidor não respondeu a {mark}");
    }

    async fn reaches(&self, state: TunnelState) {
        for _ in 0..400 {
            if self.status().state == state {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("ficou em {:?}", self.status());
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn only_the_server_reaches_a_reverse_tunnel() {
    for (ssh, port) in [(COMMON, 18101), (OPENS_AS_ASKED, 18102)] {
        let scene = Reverse::new(ssh, ssh, port).await;
        scene.start(false).await.unwrap();
        let status = scene.status();
        assert_eq!(
            (status.reach, status.error),
            (Some(Reach::ServerOnly), None)
        );
        assert!(scene.answers("localhost", "dentro").await);
        assert!(scene.answers("127.0.0.1", "ipv4").await);
        // O endereço que o servidor tem na rede.
        assert!(!scene.answers("$(hostname -i)", "rede").await);

        // Ligado de novo logo depois de parar, encontra a porta livre.
        for _ in 0..3 {
            scene.tunnels.stop(&scene.id).await;
            scene.start(false).await.unwrap();
        }
        assert!(scene.answers("localhost", "de-novo").await);
        scene.tunnels.stop(&scene.id).await;
        assert!(!scene.answers("localhost", "parado").await);
        assert!(scene.app.asked().is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_server_that_opens_to_the_network_is_noticed() {
    let scene = Reverse::new(OPENS_TO_NETWORK, OPENS_TO_NETWORK, 18103).await;
    let error = scene.start(false).await.unwrap_err();
    assert!(matches!(error, TunnelsError::Exposed), "{error}");
    assert!(!scene.answers("localhost", "fechado").await);
    scene.start(true).await.unwrap();
    assert_eq!(scene.status().reach, Some(Reach::Network));
    assert!(scene.answers("$(hostname -i)", "rede").await);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_reverse_tunnel_the_server_refuses_is_explained() {
    for (ssh, port, reason) in [
        (COMMON, 2201, "a porta 2201 já está em uso no servidor"),
        (
            COMMON,
            81,
            "o servidor recusou a porta 81; abaixo de 1024, só o administrador dele pode abrir",
        ),
        (
            NO_REVERSE,
            18104,
            "o servidor recusou a porta 18104: ele não permite túneis reversos, ou ela já está em uso",
        ),
    ] {
        let scene = Reverse::new(ssh, ssh, port).await;
        assert_eq!(scene.start(false).await.unwrap_err().to_string(), reason);
        assert_eq!(scene.status().state, TunnelState::Stopped);
    }
    let scene = Reverse::new(ONLY_REVERSE, ONLY_REVERSE, 18105).await;
    scene.start(false).await.unwrap();
    assert_eq!(scene.status().reach, Some(Reach::Unknown));
    assert!(scene.answers("localhost", "aberto").await);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "precisa do container"]
async fn a_reverse_tunnel_waits_for_the_port_after_a_drop() {
    // O servidor ainda segura a porta quando as primeiras tentativas chegam.
    let network = Network::new(Duration::from_secs(5)).await;
    let scene = Reverse::new(COMMON, network.port, 18106).await;
    scene.start(false).await.unwrap();
    network.up.send_replace(false);
    scene.reaches(TunnelState::Reconnecting).await;
    network.up.send_replace(true);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(scene.status().state, TunnelState::Reconnecting);
    scene.reaches(TunnelState::Open).await;
    assert_eq!(scene.status().reach, Some(Reach::ServerOnly));
    assert!(scene.answers("localhost", "voltou").await);
    assert!(scene.app.asked().is_empty());

    // Desligado de propósito durante uma queda, continua desligado.
    network.up.send_replace(false);
    scene.reaches(TunnelState::Reconnecting).await;
    scene.tunnels.stop(&scene.id).await;
    network.up.send_replace(true);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(scene.status().state, TunnelState::Stopped);
}
