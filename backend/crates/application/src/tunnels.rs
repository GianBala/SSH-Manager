use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sshm_domain::host::Host;
use sshm_domain::reconnection::{STEADY, wait_before};
use sshm_domain::tunnel::{Destination, Tunnel, TunnelDraft, TunnelError, TunnelId, Way};
use thiserror::Error;
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::connections::{Connections, OpenError};
use crate::ports::{
    ConnectError, ForwardError, ListenError, LocalPortError, LocalPorts, PortListener,
    SshConnection, StoreError, Stream, TunnelRepository, UserInterface,
};
use crate::{lock, log_name};

const CHECK_CONNECTION: Duration = Duration::from_secs(1);
/// Uma proibição vem na hora. Um destino que não responde pode levar minutos, e o túnel não espera.
const CHECK_DESTINATION: Duration = Duration::from_secs(3);
/// Só chega aqui o que não ficou restrito a `localhost`, e nunca sai da máquina.
const OTHER_LOOPBACK: &str = "127.0.0.2";
const FIRST_FREE_PORT: u16 = 1024;

/// Por que o servidor não abriu a porta de um túnel reverso.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServerPortError {
    #[error("a porta {0} já está em uso no servidor")]
    InUse(u16),
    #[error("o servidor recusou a porta {0}; abaixo de 1024, só o administrador dele pode abrir")]
    Reserved(u16),
    #[error(
        "o servidor recusou a porta {0}: ele não permite túneis reversos, ou ela já está em uso"
    )]
    Refused(u16),
    #[error("a conexão com o servidor caiu")]
    Closed,
}

#[derive(Debug, Error)]
pub enum TunnelsError {
    #[error("este túnel não existe mais")]
    NotFound,
    #[error(transparent)]
    Invalid(#[from] TunnelError),
    #[error("confirme antes o que este túnel deixa acessível")]
    Unacknowledged,
    #[error(transparent)]
    Port(#[from] LocalPortError),
    #[error(transparent)]
    ServerPort(#[from] ServerPortError),
    #[error("o servidor abriu a porta para outros aparelhos, e não só para ele")]
    Exposed,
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

/// Quem alcança a porta que um túnel reverso abriu no servidor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    ServerOnly,
    /// O servidor a abriu para a rede dele, e o usuário aceitou.
    Network,
    /// Não deu para conferir.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelStatus {
    pub id: TunnelId,
    pub state: TunnelState,
    /// Quando abriu, em milissegundos desde 1970.
    pub since: Option<u64>,
    /// Por que parou sozinho ou, com ele aberto, por que a última ligação falhou.
    pub error: Option<String>,
    /// Só em um túnel reverso aberto.
    pub reach: Option<Reach>,
    /// Quantas ligações há agora em um túnel reverso.
    pub links: usize,
}

impl TunnelStatus {
    fn stopped(id: &TunnelId, error: Option<String>) -> Self {
        Self {
            id: id.clone(),
            state: TunnelState::Stopped,
            since: None,
            error,
            reach: None,
            links: 0,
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

    /// O usuário leu o que um túnel reverso deixa acessível.
    pub fn acknowledge(&self, id: &TunnelId) -> Result<(), TunnelsError> {
        let found = self.repository.acknowledge(id)?;
        found.then_some(()).ok_or(TunnelsError::NotFound)
    }

    /// Com `allow_network`, um túnel reverso fica aberto mesmo que o servidor exponha a porta à rede.
    pub async fn start(&self, id: &TunnelId, allow_network: bool) -> Result<(), TunnelsError> {
        let tunnel = self.repository.get(id)?.ok_or(TunnelsError::NotFound)?;
        let reverse = matches!(tunnel.details.way, Way::Reverse { .. });
        if reverse && !tunnel.acknowledged {
            return Err(TunnelsError::Unacknowledged);
        }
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
            let listener = if reverse {
                None
            } else {
                Some(self.ports.listen(tunnel.details.local_port).await?)
            };
            let (host, connection) = self.connections.connect(&tunnel.details.host).await?;
            let connected = Connected::new(
                connection.into(),
                &host,
                &tunnel.details,
                &self.ports,
                allow_network,
            );
            Ok::<_, TunnelsError>((listener, connected.await?))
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
            ports: Arc::clone(&self.ports),
            allow_network,
            name,
            id: id.clone(),
            run,
            rule: tunnel.details,
            listener,
            stopped,
            hurry,
        };
        serving.show_open(&connected);
        tokio::spawn(serving.run(connected));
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

/// O que uma tarefa do túnel terminou.
enum Done {
    /// A conferência do que está na outra ponta, com o que deu errado.
    Checked(Option<String>),
    Link,
    /// O sinal do túnel no servidor, com `true` se alguém o encerrou de lá.
    Marked(bool),
}

/// Uma conexão que serve ao túnel.
struct Connected {
    connection: Arc<dyn SshConnection>,
    /// Começa com a conferência da outra ponta, se ela ainda não terminou.
    tasks: JoinSet<Done>,
    /// A outra ponta não respondeu. Ela pode voltar, e o túnel espera por isso.
    unreachable: Option<String>,
    /// O que chega pela porta do servidor, em um túnel reverso.
    arriving: Option<Box<dyn PortListener>>,
    reach: Option<Reach>,
}

impl Connected {
    async fn new(
        connection: Arc<dyn SshConnection>,
        host: &Host,
        rule: &TunnelDraft,
        ports: &Arc<dyn LocalPorts>,
        allow_network: bool,
    ) -> Result<Self, TunnelsError> {
        let mut connected = Self {
            connection,
            tasks: JoinSet::new(),
            unreachable: None,
            arriving: None,
            reach: None,
        };
        let ready = match &rule.way {
            Way::Local { destination } => connected.check(destination).await,
            Way::Reverse { server_port } => {
                let ports = Arc::clone(ports);
                let local_port = rule.local_port;
                connected.tasks.spawn(async move {
                    let error = ports.connect(local_port).await.err();
                    Done::Checked(error.map(|e| e.to_string()))
                });
                connected.publish(*server_port, host, allow_network).await
            }
        };
        if ready.is_ok() {
            // Só agora, porque uma chave com um comando único o executaria. As que não permitem
            // túneis já foram recusadas.
            let connection = Arc::clone(&connected.connection);
            let mark = async move { Done::Marked(connection.mark_tunnel().await) };
            connected.tasks.spawn(mark);
        } else {
            connected.connection.disconnect().await;
        }
        ready.map(|()| connected)
    }

    /// Liga ao destino e solta em seguida, só para saber se o servidor permite. Se ele demorar a
    /// responder, a conferência continua em `tasks`.
    async fn check(&mut self, destination: &Destination) -> Result<(), TunnelsError> {
        let (connection, to) = (Arc::clone(&self.connection), destination.clone());
        let mut checking = Box::pin(async move { connection.open_direct(&to).await.err() });
        let error = tokio::time::timeout(CHECK_DESTINATION, &mut checking).await;
        match error {
            Ok(None) => {}
            Ok(Some(error @ ForwardError::Unreachable)) => {
                self.unreachable = Some(format!("{destination}: {error}"));
            }
            Ok(Some(error)) => {
                let destination = destination.clone();
                return Err(TunnelsError::Destination { destination, error });
            }
            Err(_) => {
                let destination = destination.clone();
                self.tasks.spawn(async move {
                    let error = checking.await;
                    Done::Checked(error.map(|e| format!("{destination}: {e}")))
                });
            }
        }
        Ok(())
    }

    /// Abre a porta no servidor e confere quem a alcança.
    async fn publish(
        &mut self,
        port: u16,
        host: &Host,
        allow_network: bool,
    ) -> Result<(), TunnelsError> {
        let mut arriving = match self.connection.listen(port).await {
            Ok(arriving) => arriving,
            Err(ListenError::Closed) => return Err(ServerPortError::Closed.into()),
            Err(ListenError::Refused) => {
                return Err(why_refused(self.connection.as_ref(), port).await.into());
            }
        };
        // Até aqui, nada do que chegou foi atendido.
        let reach = reach_of(self.connection.as_ref(), port, host, arriving.as_mut()).await;
        if reach == Reach::Network && !allow_network {
            return Err(TunnelsError::Exposed);
        }
        self.reach = Some(reach);
        self.arriving = Some(arriving);
        Ok(())
    }
}

/// O servidor recusa sem dizer o motivo, mas uma porta que já responde está em uso.
async fn why_refused(connection: &dyn SshConnection, port: u16) -> ServerPortError {
    if answers(connection, "localhost", port).await == Some(true) {
        ServerPortError::InUse(port)
    } else if port < FIRST_FREE_PORT {
        ServerPortError::Reserved(port)
    } else {
        ServerPortError::Refused(port)
    }
}

/// O servidor pode abrir a porta para a rede mesmo sem ser pedido, e não avisa. Quando isso
/// acontece, ela também atende em um endereço que o túnel não pediu.
async fn reach_of(
    connection: &dyn SshConnection,
    port: u16,
    host: &Host,
    arriving: &mut dyn PortListener,
) -> Reach {
    match answers(connection, OTHER_LOOPBACK, port).await {
        Some(true) => {
            let arrived = tokio::time::timeout(CHECK_DESTINATION, arriving.accept()).await;
            return arrived.map_or(Reach::Unknown, |_| Reach::Network);
        }
        Some(false) => {}
        None => return Reach::Unknown,
    }
    // Nem todo sistema tem esse endereço. O próprio servidor SSH responde nele se houver.
    for ssh in [22, host.details.port] {
        if answers(connection, OTHER_LOOPBACK, ssh).await == Some(true) {
            return Reach::ServerOnly;
        }
    }
    Reach::Unknown
}

/// Se algo no servidor responde neste endereço dele, ou `None` se não dá para saber.
async fn answers(connection: &dyn SshConnection, address: &str, port: u16) -> Option<bool> {
    let to = format!("{address}:{port}").parse().ok()?;
    let asking = connection.open_direct(&to);
    match tokio::time::timeout(CHECK_DESTINATION, asking).await {
        Ok(Ok(_)) => Some(true),
        Ok(Err(ForwardError::Unreachable)) => Some(false),
        _ => None,
    }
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
    ports: Arc<dyn LocalPorts>,
    /// O usuário aceitou que a rede do servidor alcance a porta.
    allow_network: bool,
    /// Identifica o túnel no diagnóstico.
    name: String,
    id: TunnelId,
    run: u64,
    rule: TunnelDraft,
    /// A porta deste computador, em um túnel local.
    listener: Option<Box<dyn PortListener>>,
    stopped: watch::Receiver<bool>,
    hurry: Arc<Notify>,
}

/// Próxima ligação de uma porta. Sem ela, espera para sempre.
async fn next(listener: &mut Option<Box<dyn PortListener>>) -> Box<dyn Stream> {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}

impl Serving {
    fn show_open(&self, connected: &Connected) {
        let reach = match connected.reach {
            Some(Reach::Network) => ", e a rede do servidor alcança a porta",
            Some(Reach::Unknown) => ", sem saber quem alcança a porta",
            _ => "",
        };
        match &connected.unreachable {
            None => log::info!("túnel {}: aberto{reach}", self.name),
            Some(_) => log::warn!("túnel {}: aberto, mas o destino não responde", self.name),
        }
        self.board.change(&self.id, self.run, |status| {
            status.state = TunnelState::Open;
            status.since = Some(now());
            status.error.clone_from(&connected.unreachable);
            status.reach = connected.reach;
        });
    }

    /// Mantém o túnel até ele ser desligado, refazendo a conexão se ela cair.
    async fn run(mut self, mut connected: Connected) {
        let mut attempt = 0;
        let error = loop {
            let since = Instant::now();
            let ended = self.carry(&mut connected).await;
            // As ligações em andamento acabam junto com a conexão.
            connected.tasks.shutdown().await;
            connected.connection.disconnect().await;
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
                    self.show_open(&again);
                    connected = again;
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

    /// Atende quem liga na porta do túnel enquanto a conexão servir.
    async fn carry(&mut self, connected: &mut Connected) -> Ended {
        let Connected {
            connection,
            tasks,
            arriving,
            ..
        } = connected;
        let show = {
            let (board, id, run) = (self.board.clone(), self.id.clone(), self.run);
            move |error: Option<String>| {
                if error.is_some() {
                    log::warn!("túnel: uma ligação falhou");
                }
                board.change(&id, run, |status| status.error = error);
            }
        };
        let mut links = 0;
        let mut check = tokio::time::interval(CHECK_CONNECTION);
        loop {
            tokio::select! {
                _ = self.stopped.wait_for(|stop| *stop) => return Ended::Stopped,
                stream = next(&mut self.listener) => {
                    let Way::Local { destination } = &self.rule.way else { continue };
                    let (connection, to) = (Arc::clone(connection), destination.clone());
                    let far = async move {
                        let opened = connection.open_direct(&to).await;
                        opened.map_err(|e| format!("{to}: {e}"))
                    };
                    links += 1;
                    tasks.spawn(link(stream, far, show.clone()));
                }
                stream = next(arriving) => {
                    let (ports, port) = (Arc::clone(&self.ports), self.rule.local_port);
                    let far = async move {
                        ports.connect(port).await.map_err(|e| e.to_string())
                    };
                    links += 1;
                    tasks.spawn(link(stream, far, show.clone()));
                }
                Some(done) = tasks.join_next() => match done {
                    Ok(Done::Checked(None)) => {}
                    Ok(Done::Checked(error)) => show(error),
                    Ok(Done::Marked(true)) => return Ended::ByServer,
                    Ok(Done::Marked(false)) => {}
                    Ok(Done::Link) | Err(_) => links -= 1,
                },
                _ = check.tick() => {
                    if connection.is_closed() {
                        return if connection.closed_by_server() {
                            Ended::ByServer
                        } else {
                            Ended::Dropped
                        };
                    }
                    // Aqui, e não a cada ligação, para muitas delas não inundarem a tela.
                    if arriving.is_some() {
                        self.board.change(&self.id, self.run, |status| status.links = links);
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
            *status = TunnelStatus {
                state: TunnelState::Reconnecting,
                ..TunnelStatus::stopped(&self.id, Some(DROPPED.to_owned()))
            };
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
                    stream = next(&mut self.listener) => drop(stream),
                }
            }
            let connecting = async {
                let (host, connection) = self.connections.reconnect(&self.rule.host).await?;
                let connection = connection.into();
                Connected::new(
                    connection,
                    &host,
                    &self.rule,
                    &self.ports,
                    self.allow_network,
                )
                .await
            };
            let result = tokio::select! {
                _ = self.stopped.wait_for(|stop| *stop) => return Ok(None),
                result = connecting => result,
            };
            match result {
                Ok(connected) => return Ok(Some(connected)),
                Err(TunnelsError::Open(error)) if error.may_pass() => {
                    last = Some(error.to_string());
                }
                // Caiu de novo enquanto o destino era conferido.
                Err(TunnelsError::Destination {
                    error: ForwardError::Closed,
                    ..
                }) => {}
                // O servidor já aceitou esta porta antes. Ela pode estar presa pela conexão que caiu,
                // até ele perceber a queda.
                Err(TunnelsError::ServerPort(ServerPortError::Closed)) => {}
                Err(TunnelsError::ServerPort(error)) => last = Some(error.to_string()),
                Err(error) => return Err(error.to_string()),
            }
        }
        Err(last.map_or(DROPPED.to_owned(), |error| format!("{DROPPED}: {error}")))
    }
}

/// Junta quem ligou na porta ao serviço da outra ponta, até um deles terminar. `opened` recebe por que
/// não deu certo, ou nada assim que os dois se ligam.
async fn link(
    mut near: Box<dyn Stream>,
    far: impl Future<Output = Result<Box<dyn Stream>, String>>,
    opened: impl FnOnce(Option<String>),
) -> Done {
    match far.await {
        Ok(mut far) => {
            opened(None);
            // Um dos lados fechar no meio é normal, como quando se cancela o carregamento de uma
            // página.
            let _ = tokio::io::copy_bidirectional(&mut near, &mut far).await;
        }
        Err(error) => opened(Some(error)),
    }
    Done::Link
}

#[cfg(test)]
#[path = "tunnels_tests.rs"]
mod tests;
