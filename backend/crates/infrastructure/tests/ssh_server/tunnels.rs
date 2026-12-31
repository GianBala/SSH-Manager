use std::sync::Arc;
use std::time::Duration;

use sshm_application::ports::HostRepository;
use sshm_application::tunnels::{TunnelState, Tunnels};
use sshm_domain::host::{HostAuth, HostId};
use sshm_domain::tunnel::TunnelDraft;
use sshm_infrastructure::local_ports::LoopbackPorts;
use tokio::net::{TcpListener, TcpStream};

use crate::app::{App, CLASSIC_ONLY, COMMON};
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
    tunnels.start(&id).await.unwrap();
    (app, tunnels, host, id, port)
}

async fn tunnel(app: &App, host: &HostId, destination: &str) -> (Tunnels, String, u16) {
    let tunnels = Tunnels::new(
        Arc::clone(&app.connections),
        Arc::clone(&app.database) as _,
        Arc::new(LoopbackPorts),
        Arc::clone(&app.user) as _,
    );
    let port = free_port().await;
    let rule = TunnelDraft {
        name: String::new(),
        local_port: port,
        host: host.clone(),
        destination: destination.parse().unwrap(),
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
    tunnels.start(&id).await.unwrap();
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
        let started = tunnels.start(&id).await.map_err(|e| e.to_string());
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
