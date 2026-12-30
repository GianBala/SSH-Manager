use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sshm_domain::server_identity::{IdentityVerdict, ServerKey, judge};
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use thiserror::Error;
use tokio::sync::watch;

use crate::ports::{
    ConnectError, Credential, EndReason, IdentityGate, ServerKeyStore, SessionClosed, ShellEvent,
    ShellInput, ShellOutput, SshConnection, SshConnector, StoreError, TerminalSink,
};

/// Bytes enviados à tela e ainda não desenhados a partir dos quais a leitura pausa.
/// O xterm.js perde resposta com mais de ~500 kB acumulados.
const HIGH_WATERMARK: usize = 384 * 1024;
/// Dados já disponíveis são reunidos até este tamanho antes de ir para a tela.
const MAX_CHUNK: usize = 64 * 1024;

pub type SessionId = u64;

#[derive(Debug, Error)]
pub enum OpenError {
    #[error("primeira conexão com este servidor: confirme a identidade")]
    UnknownServer { presented: ServerKey },
    #[error("a identidade deste servidor mudou")]
    ServerChanged {
        presented: ServerKey,
        recorded: Vec<ServerKey>,
    },
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, Error)]
pub enum TrustError {
    #[error("a chave confirmada não é a que o servidor apresentou")]
    NotPresented,
    #[error(transparent)]
    Store(#[from] StoreError),
}

struct Session {
    input: Arc<dyn ShellInput>,
    connection: Arc<dyn SshConnection>,
    /// Bytes entregues à tela e ainda não confirmados.
    pending: watch::Sender<usize>,
    pump: tokio::task::AbortHandle,
}

type Sessions = Arc<Mutex<HashMap<SessionId, Session>>>;

pub struct TerminalSessions {
    connector: Arc<dyn SshConnector>,
    server_keys: Arc<dyn ServerKeyStore>,
    sessions: Sessions,
    /// Chaves de servidores desconhecidos à espera de confirmação do usuário.
    awaiting_trust: Mutex<HashMap<Endpoint, ServerKey>>,
    next_id: AtomicU64,
}

impl TerminalSessions {
    pub fn new(connector: Arc<dyn SshConnector>, server_keys: Arc<dyn ServerKeyStore>) -> Self {
        Self {
            connector,
            server_keys,
            sessions: Sessions::default(),
            awaiting_trust: Mutex::default(),
            next_id: AtomicU64::new(1),
        }
    }

    pub async fn open(
        &self,
        target: &Target,
        credential: &Credential,
        size: TerminalSize,
        sink: Arc<dyn TerminalSink>,
    ) -> Result<SessionId, OpenError> {
        let connection: Arc<dyn SshConnection> = self.connect(target, credential).await?.into();
        let shell = connection.open_shell(size).await?;

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (pending, watcher) = watch::channel(0);
        // O registro acontece com a trava retida: se o shell terminar de imediato,
        // a limpeza só roda depois de a sessão existir.
        let mut sessions = lock(&self.sessions);
        let pump = tokio::spawn(pump(
            id,
            shell.output,
            sink,
            pending.clone(),
            watcher,
            Arc::clone(&self.sessions),
        ));
        sessions.insert(
            id,
            Session {
                input: shell.input.into(),
                connection,
                pending,
                pump: pump.abort_handle(),
            },
        );
        Ok(id)
    }

    async fn connect(
        &self,
        target: &Target,
        credential: &Credential,
    ) -> Result<Box<dyn SshConnection>, OpenError> {
        let endpoint = target.endpoint();
        let recorded = self.server_keys.recorded(endpoint)?;
        let algorithms: Vec<String> = recorded.iter().map(|k| k.algorithm.clone()).collect();

        let refused: Arc<Mutex<Option<(IdentityVerdict, ServerKey)>>> = Arc::default();
        let gate: IdentityGate = {
            let (recorded, refused) = (recorded.clone(), Arc::clone(&refused));
            Arc::new(move |presented| match judge(presented, &recorded) {
                IdentityVerdict::Trusted => true,
                verdict => {
                    *lock(&refused) = Some((verdict, presented.clone()));
                    false
                }
            })
        };

        let result = self
            .connector
            .connect(target, credential, &algorithms, gate)
            .await;
        // A recusa de identidade vale mais que o erro genérico que ela provoca na conexão.
        match lock(&refused).take() {
            Some((IdentityVerdict::Unknown, presented)) => {
                lock(&self.awaiting_trust).insert(endpoint.clone(), presented.clone());
                Err(OpenError::UnknownServer { presented })
            }
            Some((_, presented)) => Err(OpenError::ServerChanged {
                presented,
                recorded,
            }),
            None => Ok(result?),
        }
    }

    /// Registra um servidor que o usuário confirmou. Só aceita a chave que o próprio
    /// servidor apresentou na última tentativa.
    pub fn trust(&self, endpoint: &Endpoint, fingerprint: &str) -> Result<(), TrustError> {
        let mut awaiting = lock(&self.awaiting_trust);
        let key = awaiting
            .get(endpoint)
            .filter(|k| k.fingerprint == fingerprint)
            .ok_or(TrustError::NotPresented)?;
        self.server_keys.trust(endpoint, key)?;
        awaiting.remove(endpoint);
        Ok(())
    }

    pub async fn write(&self, id: SessionId, data: Vec<u8>) -> Result<(), SessionClosed> {
        self.input(id)?.write(data).await
    }

    pub async fn resize(&self, id: SessionId, size: TerminalSize) -> Result<(), SessionClosed> {
        self.input(id)?.resize(size).await
    }

    /// A tela informa quantos bytes terminou de desenhar.
    pub fn acknowledge(&self, id: SessionId, bytes: usize) {
        if let Some(session) = lock(&self.sessions).get(&id) {
            session
                .pending
                .send_modify(|p| *p = p.saturating_sub(bytes));
        }
    }

    pub async fn close(&self, id: SessionId) {
        let session = lock(&self.sessions).remove(&id);
        if let Some(session) = session {
            session.pump.abort();
            session.connection.disconnect().await;
        }
    }

    fn input(&self, id: SessionId) -> Result<Arc<dyn ShellInput>, SessionClosed> {
        lock(&self.sessions)
            .get(&id)
            .map(|s| Arc::clone(&s.input))
            .ok_or(SessionClosed)
    }
}

/// Leva a saída do shell até a tela, no ritmo em que ela consegue desenhar.
async fn pump(
    id: SessionId,
    mut output: Box<dyn ShellOutput>,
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
    let session = lock(&sessions).remove(&id);
    sink.ended(exit.map_or(EndReason::Lost, EndReason::Exited));
    if let Some(session) = session {
        session.connection.disconnect().await;
    }
}

/// As travas protegem só dados simples, que continuam válidos mesmo após um pânico.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "terminal_sessions_tests.rs"]
mod tests;
