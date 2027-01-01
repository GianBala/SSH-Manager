use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sshm_domain::host::{Host, HostId};
use sshm_domain::os::Os;
use sshm_domain::terminal::TerminalSize;
use tokio::sync::watch;

use crate::connections::{Connections, OpenError};
use crate::files::FilesError;
use crate::ports::{
    ConnectError, EndReason, FileSystem, HostRepository, LocalShell, LocalShellError,
    SessionClosed, Shell, ShellEvent, ShellInput, ShellOutput, SshConnection, TerminalSink,
    UserInterface,
};
use crate::{lock, log_name};

/// Bytes enviados à tela e ainda não desenhados a partir dos quais a leitura pausa.
/// O xterm.js perde resposta com mais de ~500 kB acumulados.
const HIGH_WATERMARK: usize = 384 * 1024;
/// Dados já disponíveis são reunidos até este tamanho antes de ir para a tela.
const MAX_CHUNK: usize = 64 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// De quanto em quanto tempo se confere a conexão de uma sessão sem terminal.
const CHECK_EVERY: Duration = Duration::from_secs(2);
/// O canal pode acabar um instante antes de a conexão se dar por encerrada.
const CLOSING: Duration = Duration::from_millis(500);

pub type SessionId = u64;

/// Ligação com o servidor de uma sessão.
struct Remote {
    host: HostId,
    /// Endereço e porta. Dois cadastros podem ser do mesmo servidor, com usuários diferentes.
    place: String,
    connection: Arc<dyn SshConnection>,
    files: tokio::sync::Mutex<RemoteFiles>,
}

/// Aberto só quando o usuário vai aos arquivos.
#[derive(Default)]
struct RemoteFiles {
    system: Option<Arc<dyn FileSystem>>,
    /// Conexão própria, quando o servidor só aceita um canal em cada uma.
    connection: Option<Arc<dyn SshConnection>>,
}

struct Terminal {
    input: Arc<dyn ShellInput>,
    /// Bytes entregues à tela e ainda não confirmados.
    pending: watch::Sender<usize>,
    pump: tokio::task::AbortHandle,
}

struct Session {
    /// Identifica a sessão no diagnóstico.
    name: String,
    /// `None` em uma sessão que só tem arquivos.
    terminal: Option<Terminal>,
    /// `None` no terminal deste computador.
    remote: Option<Arc<Remote>>,
}

impl Remote {
    fn new(host: Host, connection: Arc<dyn SshConnection>) -> Self {
        let details = &host.details;
        Self {
            place: format!("{}:{}", details.address.to_lowercase(), details.port),
            host: host.id,
            connection,
            files: tokio::sync::Mutex::default(),
        }
    }

    /// Se os arquivos dependem de uma conexão que já caiu.
    fn is_closed(&self, files: &RemoteFiles) -> bool {
        files
            .connection
            .as_ref()
            .unwrap_or(&self.connection)
            .is_closed()
    }
}

impl Session {
    async fn finish(self) {
        if let Some(remote) = self.remote {
            remote.connection.disconnect().await;
            if let Some(connection) = remote.files.lock().await.connection.take() {
                connection.disconnect().await;
            }
        }
    }
}

type Sessions = Arc<Mutex<HashMap<SessionId, Session>>>;

pub struct TerminalSessions {
    connections: Arc<Connections>,
    local: Arc<dyn LocalShell>,
    hosts: Arc<dyn HostRepository>,
    ui: Arc<dyn UserInterface>,
    sessions: Sessions,
    next_id: AtomicU64,
}

impl TerminalSessions {
    pub fn new(
        connections: Arc<Connections>,
        local: Arc<dyn LocalShell>,
        hosts: Arc<dyn HostRepository>,
        ui: Arc<dyn UserInterface>,
    ) -> Self {
        Self {
            connections,
            local,
            hosts,
            ui,
            sessions: Sessions::default(),
            next_id: AtomicU64::new(1),
        }
    }

    pub async fn open(
        &self,
        host: &HostId,
        size: TerminalSize,
        sink: Arc<dyn TerminalSink>,
    ) -> Result<SessionId, OpenError> {
        let connected = self.connections.connect(host).await?;
        self.open_on(connected, size, sink).await
    }

    /// Abre de novo, em um shell novo, uma sessão que caiu. Não pergunta nada ao usuário.
    pub async fn reopen(
        &self,
        host: &HostId,
        size: TerminalSize,
        sink: Arc<dyn TerminalSink>,
    ) -> Result<SessionId, OpenError> {
        let connected = self.connections.reconnect(host).await?;
        self.open_on(connected, size, sink).await
    }

    async fn open_on(
        &self,
        (host, connection): (Host, Box<dyn SshConnection>),
        size: TerminalSize,
        sink: Arc<dyn TerminalSink>,
    ) -> Result<SessionId, OpenError> {
        let connection: Arc<dyn SshConnection> = connection.into();
        let name = log_name(&host.details.name);
        let shell = connection
            .open_shell(size)
            .await
            .inspect_err(|e| log::warn!("terminal em {name}: {e}"))?;
        if shell.refused {
            log::info!("sessão {name}: o servidor negou o terminal");
        }
        self.after_connecting(&host, Arc::clone(&connection), !shell.refused);
        let remote = Remote::new(host, connection);
        Ok(self.start(name, shell, Some(Arc::new(remote)), sink))
    }

    /// Abre uma sessão só para os arquivos de um servidor, sem terminal.
    pub async fn open_files(&self, host: &HostId) -> Result<SessionId, OpenError> {
        let (host, connection) = self.connections.connect(host).await?;
        let connection: Arc<dyn SshConnection> = connection.into();
        let name = format!("{}, só arquivos", log_name(&host.details.name));
        let system = match connection.open_files().await {
            Ok(system) => system,
            Err(error) => {
                log::warn!("sessão {name}: {error}");
                connection.disconnect().await;
                return Err(error.into());
            }
        };
        // Nada é executado para descobrir o sistema: a chave pode estar limitada a um comando.
        self.after_connecting(&host, Arc::clone(&connection), false);
        let mut remote = Remote::new(host, connection);
        remote.files.get_mut().system = Some(system);
        log::info!("sessão {name}: aberta");
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session = Session {
            name,
            terminal: None,
            remote: Some(Arc::new(remote)),
        };
        lock(&self.sessions).insert(id, session);
        Ok(id)
    }

    pub async fn open_local(
        &self,
        size: TerminalSize,
        sink: Arc<dyn TerminalSink>,
    ) -> Result<SessionId, LocalShellError> {
        let name = "terminal deste computador".to_owned();
        let shell = self
            .local
            .open(size)
            .await
            .inspect_err(|e| log::warn!("{name}: {e}"))?;
        Ok(self.start(name, shell, None, sink))
    }

    fn start(
        &self,
        name: String,
        shell: Shell,
        remote: Option<Arc<Remote>>,
        sink: Arc<dyn TerminalSink>,
    ) -> SessionId {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let connection = remote.as_ref().map(|r| Arc::clone(&r.connection));
        if shell.refused {
            sink.refused();
        }
        let (pending, watcher) = watch::channel(0);
        // O registro acontece com a trava retida: se o shell terminar de imediato,
        // a limpeza só roda depois de a sessão existir.
        let mut sessions = lock(&self.sessions);
        let pump = tokio::spawn(pump(
            id,
            shell.output,
            connection,
            shell.refused,
            sink,
            pending.clone(),
            watcher,
            Arc::clone(&self.sessions),
        ));
        sessions.insert(
            id,
            Session {
                name,
                terminal: Some(Terminal {
                    input: shell.input.into(),
                    pending,
                    pump: pump.abort_handle(),
                }),
                remote,
            },
        );
        id
    }

    /// Anota a conexão e descobre o sistema do servidor. Muitos o dizem ao se apresentar; aos
    /// demais ele é perguntado só uma vez, e nunca sem `commands`: em uma chave limitada a um
    /// comando, a pergunta o repetiria.
    fn after_connecting(&self, host: &Host, connection: Arc<dyn SshConnection>, commands: bool) {
        // São anotações de conveniência: uma falha aqui não atrapalha a sessão.
        let _ = self.hosts.record_connection(&host.id);
        let ui = Arc::clone(&self.ui);
        ui.hosts_changed();
        if host.os.is_some_and(|os| os != Os::Generic) {
            return;
        }
        if let Some(os) = Os::from_software(connection.software()) {
            let _ = self.hosts.set_os(&host.id, os);
            return ui.hosts_changed();
        }
        if host.os.is_some() || !commands {
            return;
        }
        // Fica marcado antes de tentar. Se o servidor for restrito e derrubar a conexão por
        // causa do canal extra, isso não se repete na próxima vez.
        let _ = self.hosts.set_os(&host.id, Os::Generic);
        let (hosts, id) = (Arc::clone(&self.hosts), host.id.clone());
        tokio::spawn(async move {
            let probe = connection.run(Os::PROBE, &[]);
            if let Ok(Ok(output)) = tokio::time::timeout(PROBE_TIMEOUT, probe).await {
                let os = Os::detect(&String::from_utf8_lossy(&output.stdout));
                let _ = hosts.set_os(&id, os);
                ui.hosts_changed();
            }
        });
    }

    /// Arquivos do servidor de uma sessão.
    pub(crate) async fn files(&self, id: SessionId) -> Result<Arc<dyn FileSystem>, FilesError> {
        let (remote, only_files) = {
            let sessions = lock(&self.sessions);
            let session = sessions.get(&id).ok_or(SessionClosed)?;
            let remote = session.remote.clone().ok_or(SessionClosed)?;
            (remote, session.terminal.is_none())
        };
        let mut files = remote.files.lock().await;
        if only_files && remote.is_closed(&files) {
            // Sem terminal, ninguém acompanha a queda. Quem usa os arquivos pode estar só atualizando
            // a tela, o que não justifica pedir uma senha.
            let (_, connection) = self.connections.reconnect(&remote.host).await?;
            let system = connection.open_files().await.map_err(OpenError::from)?;
            *files = RemoteFiles {
                system: Some(system),
                connection: Some(connection.into()),
            };
        }
        if let Some(system) = &files.system {
            return Ok(Arc::clone(system));
        }
        let system = match remote.connection.open_files().await {
            Ok(system) => system,
            Err(error @ ConnectError::NoFileAccess) => return Err(OpenError::from(error).into()),
            // Há servidores que só aceitam um canal por conexão, e o terminal já o usa.
            Err(_) => {
                let (_, connection) = if only_files {
                    self.connections.reconnect(&remote.host).await?
                } else {
                    self.connections.connect(&remote.host).await?
                };
                let system = connection.open_files().await.map_err(OpenError::from)?;
                files.connection = Some(connection.into());
                system
            }
        };
        files.system = Some(Arc::clone(&system));
        Ok(system)
    }

    /// Esquece um acesso a arquivos que caiu, para o próximo uso abrir outro.
    pub(crate) async fn reset_files(&self, id: SessionId) {
        if let Ok(remote) = self.remote(id) {
            let old = std::mem::take(&mut *remote.files.lock().await);
            if let Some(connection) = old.connection {
                connection.disconnect().await;
            }
        }
    }

    /// Em qual servidor a sessão está, qualquer que seja o usuário.
    pub(crate) fn place(&self, id: SessionId) -> Result<String, SessionClosed> {
        Ok(self.remote(id)?.place.clone())
    }

    pub(crate) fn host(&self, id: SessionId) -> Result<HostId, SessionClosed> {
        Ok(self.remote(id)?.host.clone())
    }

    fn remote(&self, id: SessionId) -> Result<Arc<Remote>, SessionClosed> {
        lock(&self.sessions)
            .get(&id)
            .and_then(|s| s.remote.clone())
            .ok_or(SessionClosed)
    }

    pub async fn write(&self, id: SessionId, data: Vec<u8>) -> Result<(), SessionClosed> {
        self.input(id)?.write(data).await
    }

    pub async fn resize(&self, id: SessionId, size: TerminalSize) -> Result<(), SessionClosed> {
        self.input(id)?.resize(size).await
    }

    /// A tela informa quantos bytes terminou de desenhar.
    pub fn acknowledge(&self, id: SessionId, bytes: usize) {
        let sessions = lock(&self.sessions);
        if let Some(terminal) = sessions.get(&id).and_then(|s| s.terminal.as_ref()) {
            terminal
                .pending
                .send_modify(|p| *p = p.saturating_sub(bytes));
        }
    }

    pub async fn close(&self, id: SessionId) {
        let session = lock(&self.sessions).remove(&id);
        if let Some(session) = session {
            log::info!("sessão {}: fechada", session.name);
            if let Some(terminal) = &session.terminal {
                terminal.pump.abort();
            }
            session.finish().await;
        }
    }

    /// Encerra tudo, como quando a tela recomeça e perde as sessões que tinha.
    pub async fn close_all(&self) {
        let ids: Vec<_> = lock(&self.sessions).keys().copied().collect();
        for id in ids {
            self.close(id).await;
        }
    }

    fn input(&self, id: SessionId) -> Result<Arc<dyn ShellInput>, SessionClosed> {
        lock(&self.sessions)
            .get(&id)
            .and_then(|s| s.terminal.as_ref())
            .map(|t| Arc::clone(&t.input))
            .ok_or(SessionClosed)
    }
}

/// Por que o canal acabou sem o código do shell. Só uma queda pode ser refeita sozinha: com a conexão
/// de pé, ou depois de um aviso do servidor, alguém quis encerrar a sessão.
async fn reason(connection: &dyn SshConnection) -> EndReason {
    let closing = async {
        while !connection.is_closed() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let closed = tokio::time::timeout(CLOSING, closing).await.is_ok();
    if closed && !connection.closed_by_server() {
        EndReason::Lost
    } else {
        EndReason::Closed
    }
}

/// Leva a saída do shell até a tela, no ritmo em que ela consegue desenhar. Com o terminal negado, a
/// `connection` continua valendo para os arquivos. O terminal deste computador não tem uma.
#[allow(clippy::too_many_arguments)]
async fn pump(
    id: SessionId,
    mut output: Box<dyn ShellOutput>,
    connection: Option<Arc<dyn SshConnection>>,
    refused: bool,
    sink: Arc<dyn TerminalSink>,
    pending: watch::Sender<usize>,
    mut watcher: watch::Receiver<usize>,
    sessions: Sessions,
) {
    let mut exit = None;
    let mut next = output.next().await;
    while let Some(event) = next.take() {
        match event {
            ShellEvent::Exit(code) => exit = Some(code),
            ShellEvent::Data(mut data) => {
                // Junta só o que já chegou: não há espera, então a digitação não atrasa.
                while data.len() < MAX_CHUNK {
                    match tokio::time::timeout(Duration::ZERO, output.next()).await {
                        Ok(Some(ShellEvent::Data(more))) => data.extend_from_slice(&more),
                        Ok(Some(ShellEvent::Exit(code))) => exit = Some(code),
                        Ok(None) | Err(_) => break,
                    }
                }
                pending.send_modify(|p| *p += data.len());
                sink.output(data);
                if watcher.wait_for(|p| *p < HIGH_WATERMARK).await.is_err() {
                    break;
                }
            }
        }
        next = output.next().await;
    }
    // O código não diz o motivo: com a chave limitada aos arquivos, o servidor do Linux termina com 1
    // e o do Windows com 0.
    if let Some(connection) = connection.as_ref().filter(|_| refused) {
        while !connection.is_closed() {
            tokio::time::sleep(CHECK_EVERY).await;
        }
        exit = None;
    }
    let end = match (exit, connection) {
        (Some(code), _) => EndReason::Exited(code),
        (None, Some(connection)) => reason(connection.as_ref()).await,
        (None, None) => EndReason::Lost,
    };
    let session = lock(&sessions).remove(&id);
    sink.ended(end);
    if let Some(session) = session {
        let name = &session.name;
        match end {
            EndReason::Exited(code) => log::info!("sessão {name}: encerrada com o código {code}"),
            EndReason::Closed => log::info!("sessão {name}: encerrada pelo servidor"),
            EndReason::Lost => log::warn!("sessão {name}: a conexão caiu"),
        }
        session.finish().await;
    }
}

#[cfg(test)]
#[path = "terminal_sessions_tests.rs"]
mod tests;
