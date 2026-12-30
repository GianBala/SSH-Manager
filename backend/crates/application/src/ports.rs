use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use thiserror::Error;

#[derive(Debug, Clone)]
pub enum Credential {
    Password(Secret),
    KeyFile {
        path: PathBuf,
        passphrase: Option<Secret>,
    },
}

#[derive(Debug, Error)]
#[error("não foi possível acessar os dados salvos: {0}")]
pub struct StoreError(pub String);

/// Registro das identidades de servidores já confirmadas.
pub trait ServerKeyStore: Send + Sync {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError>;
    fn trust(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError>;
}

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("não foi possível alcançar o servidor: {0}")]
    Unreachable(String),
    #[error("o servidor demorou demais para responder")]
    TimedOut,
    /// A checagem de identidade recusou a chave do servidor.
    #[error("a identidade do servidor não foi aceita")]
    IdentityRejected,
    #[error("o servidor recusou a autenticação")]
    AuthenticationFailed,
    #[error("a chave está protegida: informe a passphrase correta")]
    PassphraseRequired,
    #[error("não foi possível ler a chave privada: {0}")]
    KeyUnreadable(String),
    #[error("falha na conexão SSH: {0}")]
    Protocol(String),
}

/// Decide se a chave apresentada pelo servidor é aceita, antes de enviar credenciais.
pub type IdentityGate = Arc<dyn Fn(&ServerKey) -> bool + Send + Sync>;

#[async_trait]
pub trait SshConnector: Send + Sync {
    /// `known_algorithms` vem primeiro na negociação, para o servidor apresentar
    /// a mesma chave que já foi registrada.
    async fn connect(
        &self,
        target: &Target,
        credential: &Credential,
        known_algorithms: &[String],
        gate: IdentityGate,
    ) -> Result<Box<dyn SshConnection>, ConnectError>;
}

#[async_trait]
pub trait SshConnection: Send + Sync {
    async fn open_shell(&self, size: TerminalSize) -> Result<Shell, ConnectError>;
    async fn disconnect(&self);
}

pub struct Shell {
    pub input: Box<dyn ShellInput>,
    pub output: Box<dyn ShellOutput>,
}

#[derive(Debug, Error)]
#[error("a sessão foi encerrada")]
pub struct SessionClosed;

#[async_trait]
pub trait ShellInput: Send + Sync {
    async fn write(&self, data: Vec<u8>) -> Result<(), SessionClosed>;
    async fn resize(&self, size: TerminalSize) -> Result<(), SessionClosed>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellEvent {
    Data(Vec<u8>),
    Exit(u32),
}

#[async_trait]
pub trait ShellOutput: Send {
    /// Próximo evento, ou `None` quando a conexão acaba. Precisa ser seguro cancelar a espera.
    async fn next(&mut self) -> Option<ShellEvent>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// O shell terminou, como após `exit`.
    Exited(u32),
    /// A conexão caiu sem o shell terminar.
    Lost,
}

/// Destino da saída do terminal, normalmente a tela.
pub trait TerminalSink: Send + Sync {
    fn output(&self, data: Vec<u8>);
    fn ended(&self, reason: EndReason);
}
