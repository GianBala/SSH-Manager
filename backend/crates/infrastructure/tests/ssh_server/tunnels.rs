use std::sync::Arc;
use std::time::Duration;

use sshm_application::tunnels::{TunnelState, Tunnels};
use sshm_domain::host::HostId;
use sshm_domain::tunnel::TunnelDraft;
use sshm_infrastructure::local_ports::LoopbackPorts;
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};

use crate::app::{App, CLASSIC_ONLY, COMMON};

async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

async fn scene(destination: &str) -> (App, Tunnels, HostId, String, u16) {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    app.open(&host).await.unwrap();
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
    tunnels.start(&id).await.unwrap();
    (app, tunnels, host, id, port)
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
    let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut rest = Vec::new();
    let _ = client.read_to_end(&mut rest).await;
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
