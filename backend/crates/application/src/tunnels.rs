use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sshm_domain::reconnection::{STEADY, wait_before};
use sshm_domain::tunnel::{Destination, Tunnel, TunnelDraft, TunnelError, TunnelId};
use thiserror::Error;
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::connections::{Connections, OpenError};
use crate::ports::{
    ConnectError, ForwardError, LocalPortError, LocalPorts, PortListener, SshConnection,
    StoreError, Stream, TunnelRepository, UserInterface,
};
use crate::{lock, log_name};

const CHECK_CONNECTION: Duration = Duration::from_secs(1);
/// Uma proibição vem na hora. Um destino que não responde pode levar minutos, e o túnel não espera.
const CHECK_DESTINATION: Duration = Duration::from_secs(3);

#[derive(Debug, Error)]
pub enum TunnelsError {
    #[error("este túnel não existe mais")]
    NotFound,
    #[error(transparent)]
    Invalid(#[from] TunnelError),
    #[error(transparent)]
    Port(#[from] LocalPortError),
    #[error(transparent)]
    Open(#[from] OpenError),
    #[error("{destination}: {error}")]
    Destination {
        destination: Destination,
        error: ForwardError,
    },
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelState {
    Stopped,
    Starting,
    Open,
    /// A conexão caiu, e o túnel tenta refazê-la com a porta ainda reservada.
    Reconnecting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelStatus {
    pub id: TunnelId,
    pub state: TunnelState,
    /// Quando abriu, em milissegundos desde 1970.
    pub since: Option<u64>,
    /// Por que parou sozinho ou, com ele aberto, por que a última ligação falhou.
    pub error: Option<String>,
}

impl TunnelStatus {
    fn stopped(id: &TunnelId, error: Option<String>) -> Self {
        Self {
            id: id.clone(),
            state: TunnelState::Stopped,
            since: None,
            error,
        }
    }
}

struct Active {
    /// Distingue esta abertura de outra do mesmo túnel.
    run: u64,
    status: TunnelStatus,
    stop: watch::Sender<bool>,
    /// O usuário não quer esperar pela próxima tentativa.
    hurry: Arc<Notify>,
}

/// Túneis abertos, compartilhados com as tarefas que cuidam deles.
#[derive(Clone)]
struct Board {
    active: Arc<Mutex<HashMap<TunnelId, Active>>>,
    ui: Arc<dyn UserInterface>,
}

impl Board {
    fn change(&self, id: &TunnelId, run: u64, change: impl FnOnce(&mut TunnelStatus)) {
        let mut active = lock(&self.active);
        let Some(entry) = active.get_mut(id).filter(|a| a.run == run) else {
            return;
        };
        let before = entry.status.clone();
        change(&mut entry.status);
        if entry.status != before {
            self.ui.tunnel_changed(entry.status.clone());
        }
    }

    fn finish(&self, id: &TunnelId, run: u64, error: Option<String>) {
        let mut active = lock(&self.active);
        if active.get(id).is_some_and(|a| a.run == run) {
            active.remove(id);
            self.ui.tunnel_changed(TunnelStatus::stopped(id, error));
        }
    }
}

/// Regras de túnel salvas, e os túneis abertos. Cada um tem a própria conexão, que independe das
/// sessões de terminal.
pub struct Tunnels {
    connections: Arc<Connections>,
    repository: Arc<dyn TunnelRepository>,
    ports: Arc<dyn LocalPorts>,
    board: Board,
    next_run: AtomicU64,
    removed: Mutex<Option<Tunnel>>,
}

impl Tunnels {
    pub fn new(
        connections: Arc<Connections>,
        repository: Arc<dyn TunnelRepository>,
        ports: Arc<dyn LocalPorts>,
        ui: Arc<dyn UserInterface>,
    ) -> Self {
        Self {
            connections,
            repository,
            ports,
            board: Board {
                active: Arc::default(),
                ui,
            },
            next_run: AtomicU64::new(1),
            removed: Mutex::default(),
        }
    }

    pub fn list(&self) -> Result<Vec<(Tunnel, TunnelStatus)>, TunnelsError> {
        let active = lock(&self.board.active);
        let status = |id: &TunnelId| match active.get(id) {
            Some(a) => a.status.clone(),
            None => TunnelStatus::stopped(id, None),
        };
        let tunnels = self.repository.list()?.into_iter();
        Ok(tunnels
            .map(|t| {
                let status = status(&t.id);
                (t, status)
            })
            .collect())
    }

    pub fn create(&self, details: TunnelDraft) -> Result<Tunnel, TunnelsError> {
        Ok(self.repository.insert(&details.cleaned()?)?)
    }

    /// Um túnel aberto é encerrado: ele ainda usaria a regra antiga.
    pub async fn update(&self, id: &TunnelId, details: TunnelDraft) -> Result<(), TunnelsError> {
        let details = details.cleaned()?;
        self.stop(id).await;
        let found = self.repository.update(id, &details)?;
        found.then_some(()).ok_or(TunnelsError::NotFound)
    }

    pub async fn remove(&self, id: &TunnelId) -> Result<(), TunnelsError> {
        self.stop(id).await;
        let tunnel = self.repository.remove(id)?;
        *lock(&self.removed) = Some(tunnel.ok_or(TunnelsError::NotFound)?);
        Ok(())
    }

    /// Desfaz a remoção mais recente.
    pub fn restore(&self, id: &TunnelId) -> Result<(), TunnelsError> {
        let tunnel = lock(&self.removed)
            .take_if(|t| t.id == *id)
            .ok_or(TunnelsError::NotFound)?;
        Ok(self.repository.restore(&tunnel)?)
    }

    pub async fn start(&self, id: &TunnelId) -> Result<(), TunnelsError> {
        let tunnel = self.repository.get(id)?.ok_or(TunnelsError::NotFound)?;
        let run = self.next_run.fetch_add(1, Ordering::Relaxed);
        let (stop, mut stopped) = watch::channel(false);
        let hurry = Arc::new(Notify::new());
        {
            let mut active = lock(&self.board.active);
            if let Some(active) = active.get(id) {
                if active.status.state == TunnelState::Reconnecting {
                    active.hurry.notify_one();
                }
                return Ok(());
            }
            let status = TunnelStatus {
                state: TunnelState::Starting,
                ..TunnelStatus::stopped(id, None)
            };
            self.board.ui.tunnel_changed(status.clone());
            active.insert(
                id.clone(),
                Active {
                    run,
                    status,
                    stop,
                    hurry: Arc::clone(&hurry),
                },
            );
        }

        let opening = async {
            // A porta primeiro: se estiver ocupada, nem vale a pena conectar.
            let listener = self.ports.listen(tunnel.details.local_port).await?;
            let (_, connection) = self.connections.connect(&tunnel.details.host).await?;
            let connected = reach(connection.into(), &tunnel.details.destination).await?;
            Ok::<_, TunnelsError>((listener, connected))
        };
        let opened = tokio::select! {
            opened = opening => opened,
            _ = stopped.wait_for(|stop| *stop) => {
                Err(OpenError::Connect(ConnectError::Cancelled).into())
            }
        };
        let name = log_name(&tunnel.details.name);
        let (listener, connected) = opened.inspect_err(|error| {
            let mut shown = None;
            match error {
                TunnelsError::Open(OpenError::Connect(ConnectError::Cancelled)) => {
                    log::info!("túnel {name}: cancelado");
                }
                // O diagnóstico não guarda endereços.
                TunnelsError::Destination { error: cause, .. } => {
                    log::warn!("túnel {name}: {cause}");
                    shown = Some(error.to_string());
                }
                error => log::warn!("túnel {name}: {error}"),
            }
            self.board.finish(id, run, shown);
        })?;
        let serving = Serving {
            board: self.board.clone(),
            connections: Arc::clone(&self.connections),
            name,
            id: id.clone(),
            run,
            rule: tunnel.details,
            listener,
            stopped,
            hurry,
        };
        serving.show_open(connected.unreachable);
        tokio::spawn(serving.run(connected.connection, connected.links));
        Ok(())
    }

    /// Encerra o túnel e espera a porta ficar livre.
    pub async fn stop(&self, id: &TunnelId) {
        let stop = lock(&self.board.active).get(id).map(|a| a.stop.clone());
        if let Some(stop) = stop {
            stop.send_replace(true);
            stop.closed().await;
        }
    }
}

fn now() -> u64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Uma conexão que serve ao túnel.
struct Connected {
    connection: Arc<dyn SshConnection>,
    /// Começa com a conferência do destino, se ela ainda não terminou.
    links: JoinSet<Option<ForwardError>>,
    unreachable: Option<ForwardError>,
}

/// Confere se o servidor permite o túnel. Um destino fora do ar pode voltar, e o túnel espera por ele.
async fn reach(
    connection: Arc<dyn SshConnection>,
    destination: &Destination,
) -> Result<Connected, TunnelsError> {
    let mut links = JoinSet::new();
    let unreachable = match check(&connection, destination, &mut links).await {
        Ok(()) => None,
        Err(error @ ForwardError::Unreachable) => Some(error),
        Err(error) => {
            connection.disconnect().await;
            let destination = destination.clone();
            return Err(TunnelsError::Destination { destination, error });
        }
    };
    Ok(Connected {
        connection,
        links,
        unreachable,
    })
}

/// Por que a conexão de um túnel deixou de servir.
enum Ended {
    Stopped,
    /// O servidor avisou que a encerrava. Refazê-la seria insistir contra a vontade dele.
    ByServer,
    Dropped,
}

const DROPPED: &str = "a conexão com o servidor caiu";

struct Serving {
    board: Board,
    connections: Arc<Connections>,
    /// Identifica o túnel no diagnóstico.
    name: String,
    id: TunnelId,
    run: u64,
    rule: TunnelDraft,
    listener: Box<dyn PortListener>,
    stopped: watch::Receiver<bool>,
    hurry: Arc<Notify>,
}

impl Serving {
    fn show_open(&self, unreachable: Option<ForwardError>) {
        match &unreachable {
            None => log::info!("túnel {}: aberto", self.name),
            Some(error) => log::warn!("túnel {}: aberto, mas {error}", self.name),
        }
        self.board.change(&self.id, self.run, |status| {
            status.state = TunnelState::Open;
            status.since = Some(now());
            status.error = unreachable.map(|e| format!("{}: {e}", self.rule.destination));
        });
    }

    /// Mantém o túnel até ele ser desligado, refazendo a conexão se ela cair.
    async fn run(
        mut self,
        mut connection: Arc<dyn SshConnection>,
        mut links: JoinSet<Option<ForwardError>>,
    ) {
        let mut attempt = 0;
        let error = loop {
            let since = Instant::now();
            let ended = self.carry(&connection, &mut links).await;
            // As ligações em andamento acabam junto com a conexão.
            links.shutdown().await;
            connection.disconnect().await;
            match ended {
                Ended::Stopped => break None,
                Ended::ByServer => break Some("o servidor encerrou a conexão".to_owned()),
                Ended::Dropped => {}
            }
            if since.elapsed() >= STEADY {
                attempt = 0;
            }
            match self.reopen(&mut attempt).await {
                Ok(Some(again)) => {
                    self.show_open(again.unreachable);
                    (connection, links) = (again.connection, again.links);
                }
                Ok(None) => break None,
                Err(error) => break Some(error),
            }
        };
        match &error {
            // O diagnóstico não guarda endereços.
            Some(_) => log::warn!("túnel {}: parou depois de uma queda", self.name),
            None => log::info!("túnel {}: fechado", self.name),
        }
        // Quem mandou parar espera a porta ficar livre, e `stopped` avisa isso ao ser solto.
        drop(self.listener);
        self.board.finish(&self.id, self.run, error);
        drop(self.stopped);
    }

    /// Atende os programas deste computador enquanto a conexão servir.
    async fn carry(
        &mut self,
        connection: &Arc<dyn SshConnection>,
        links: &mut JoinSet<Option<ForwardError>>,
    ) -> Ended {
        let destination = Arc::new(self.rule.destination.clone());
        let show = {
            let (board, id, run) = (self.board.clone(), self.id.clone(), self.run);
            let destination = Arc::clone(&destination);
            move |error: Option<ForwardError>| {
                let error = error.map(|e| {
                    log::warn!("túnel: uma ligação falhou: {e}");
                    format!("{destination}: {e}")
                });
                board.change(&id, run, |status| status.error = error);
            }
        };
        let mut check = tokio::time::interval(CHECK_CONNECTION);
        loop {
            tokio::select! {
                _ = self.stopped.wait_for(|stop| *stop) => return Ended::Stopped,
                stream = self.listener.accept() => {
                    let (connection, destination) = (Arc::clone(connection), Arc::clone(&destination));
                    let show = show.clone();
                    links.spawn(async move {
                        link(stream, connection.as_ref(), &destination, show).await;
                        None
                    });
                }
                Some(ended) = links.join_next() => {
                    if let Ok(Some(error)) = ended {
                        show(Some(error));
                    }
                }
                _ = check.tick() => {
                    if connection.is_closed() {
                        return if connection.closed_by_server() {
                            Ended::ByServer
                        } else {
                            Ended::Dropped
                        };
                    }
                }
            }
        }
    }

    /// Refaz a conexão, com esperas cada vez maiores. `None` se o usuário parou o túnel, e um erro se
    /// não adianta insistir.
    async fn reopen(&mut self, attempt: &mut u32) -> Result<Option<Connected>, String> {
        log::warn!("túnel {}: {DROPPED}, e será refeita", self.name);
        self.board.change(&self.id, self.run, |status| {
            status.state = TunnelState::Reconnecting;
            status.since = None;
            status.error = Some(DROPPED.to_owned());
        });
        let mut last = None;
        while let Some(wait) = wait_before(*attempt) {
            *attempt += 1;
            let wait = tokio::time::sleep(wait);
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    _ = self.stopped.wait_for(|stop| *stop) => return Ok(None),
                    () = &mut wait => break,
                    () = self.hurry.notified() => break,
                    // Quem chega agora é dispensado na hora, em vez de esperar sem resposta.
                    stream = self.listener.accept() => drop(stream),
                }
            }
            let (host, destination) = (&self.rule.host, &self.rule.destination);
            let connecting = async {
                let (_, connection) = self.connections.reconnect(host).await?;
                reach(connection.into(), destination).await
            };
            let result = tokio::select! {
                _ = self.stopped.wait_for(|stop| *stop) => return Ok(None),
                result = connecting => result,
            };
            match result {
                Ok(connected) => return Ok(Some(connected)),
                Err(TunnelsError::Open(error)) if error.may_pass() => last = Some(error),
                // Caiu de novo enquanto o destino era conferido.
                Err(TunnelsError::Destination {
                    error: ForwardError::Closed,
                    ..
                }) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Err(last.map_or(DROPPED.to_owned(), |error| format!("{DROPPED}: {error}")))
    }
}

/// Liga ao destino e solta em seguida, só para saber se o servidor permite. Se ele demorar a
/// responder, a conferência continua em `links`.
async fn check(
    connection: &Arc<dyn SshConnection>,
    destination: &Destination,
    links: &mut JoinSet<Option<ForwardError>>,
) -> Result<(), ForwardError> {
    let (connection, destination) = (Arc::clone(connection), destination.clone());
    links.spawn(async move { connection.open_direct(&destination).await.err() });
    match tokio::time::timeout(CHECK_DESTINATION, links.join_next()).await {
        Ok(Some(Ok(Some(error)))) => Err(error),
        _ => Ok(()),
    }
}

/// Junta um programa deste computador ao serviço do outro lado, até um deles terminar. `opened`
/// recebe por que não deu certo, ou nada assim que os dois se ligam.
async fn link(
    mut near: Box<dyn Stream>,
    connection: &dyn SshConnection,
    destination: &Destination,
    opened: impl FnOnce(Option<ForwardError>),
) {
    match connection.open_direct(destination).await {
        Ok(mut far) => {
            opened(None);
            // Um dos lados fechar no meio é normal, como quando se cancela o carregamento de uma
            // página.
            let _ = tokio::io::copy_bidirectional(&mut near, &mut far).await;
        }
        Err(error) => opened(Some(error)),
    }
}

#[cfg(test)]
#[path = "tunnels_tests.rs"]
mod tests;
