//! Tradução entre a tela e os casos de uso. Nenhuma regra de negócio mora aqui.

pub mod backup;
pub mod desktop;
pub mod external;
pub mod files;
pub mod hosts;
pub mod keys;
pub mod screen;
pub mod snippets;
pub mod terminal;
pub mod this_computer;
pub mod tunnels;

use serde::Serialize;
use sshm_application::backup::BackupError;
use sshm_application::connections::{OpenError, TrustError};
use sshm_application::edits::EditError;
use sshm_application::files::FilesError;
use sshm_application::hosts::HostsError;
use sshm_application::keys::{InstallError, KeysError};
use sshm_application::ports::{
    ConnectError, KeyStoreError, LocalShellError, OpenFileError, SessionClosed, StoreError,
};
use sshm_application::snippets::SnippetsError;
use sshm_application::tunnels::TunnelsError;
use sshm_domain::key::{KeyName, KeyNameError};
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::tunnel::TunnelError;

#[derive(Serialize)]
pub struct ServerKeyDto {
    algorithm: String,
    fingerprint: String,
}

impl From<ServerKey> for ServerKeyDto {
    fn from(key: ServerKey) -> Self {
        Self {
            algorithm: key.algorithm,
            fingerprint: key.fingerprint,
        }
    }
}

/// Erro com um código estável, para a tela decidir o que mostrar.
#[derive(Serialize)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CommandError {
    UnknownServer {
        presented: ServerKeyDto,
    },
    ServerChanged {
        presented: ServerKeyDto,
        recorded: Vec<ServerKeyDto>,
    },
    PassphraseRequired {
        message: String,
    },
    /// O arquivo remoto mudou desde que foi aberto no editor.
    ChangedOnServer,
    /// O programa escolhido foi desinstalado ou mudou de lugar.
    ProgramMissing,
    /// O usuário desistiu; não há o que avisar.
    Cancelled,
    /// O sistema não tem como pedir a permissão; o usuário pode executar o comando.
    NeedsTerminal {
        command: String,
    },
    /// A chave a autorizar já está na lista, desativada; dá para reativá-la.
    KeyInactive,
    /// O servidor abriria a porta do túnel reverso para a rede dele.
    Exposed,
    /// Não há conexão com o servidor, e uma nova tentativa pode funcionar.
    Unavailable {
        message: String,
    },
    Failed {
        message: String,
    },
}

pub type CommandResult<T> = Result<T, CommandError>;

fn failed(error: impl std::fmt::Display) -> CommandError {
    CommandError::Failed {
        message: error.to_string(),
    }
}

impl From<OpenError> for CommandError {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::UnknownServer { presented } => Self::UnknownServer {
                presented: presented.into(),
            },
            OpenError::ServerChanged {
                presented,
                recorded,
            } => Self::ServerChanged {
                presented: presented.into(),
                recorded: recorded.into_iter().map(Into::into).collect(),
            },
            OpenError::Connect(ConnectError::Cancelled) => Self::Cancelled,
            error => failed(error),
        }
    }
}

impl From<InstallError> for CommandError {
    fn from(error: InstallError) -> Self {
        match error {
            InstallError::Open(error) => error.into(),
            error => failed(error),
        }
    }
}

impl From<KeysError> for CommandError {
    fn from(error: KeysError) -> Self {
        let message = error.to_string();
        match error {
            KeysError::Key(KeyStoreError::PassphraseRequired) => {
                Self::PassphraseRequired { message }
            }
            _ => Self::Failed { message },
        }
    }
}

impl From<FilesError> for CommandError {
    fn from(error: FilesError) -> Self {
        match error {
            // A tela oferece conectar de novo, o que uma pasta sem permissão não justifica.
            FilesError::Open(error) => match error.into() {
                Self::Failed { message } => Self::Unavailable { message },
                known => known,
            },
            error => failed(error),
        }
    }
}

impl From<TunnelsError> for CommandError {
    fn from(error: TunnelsError) -> Self {
        match error {
            TunnelsError::Open(error) => error.into(),
            TunnelsError::Exposed => Self::Exposed,
            error => failed(error),
        }
    }
}

impl From<EditError> for CommandError {
    fn from(error: EditError) -> Self {
        match error {
            EditError::Files(error) => error.into(),
            EditError::ChangedOnServer => Self::ChangedOnServer,
            EditError::Program(OpenFileError::ProgramMissing) => Self::ProgramMissing,
            error => failed(error),
        }
    }
}

macro_rules! plain_errors {
    ($($error:ty),*) => {
        $(impl From<$error> for CommandError {
            fn from(error: $error) -> Self {
                failed(error)
            }
        })*
    };
}
plain_errors!(
    HostsError,
    TrustError,
    KeyNameError,
    SessionClosed,
    LocalShellError,
    StoreError,
    SnippetsError,
    BackupError,
    TunnelError
);

/// Nome de uma chave que a tela recebeu da lista.
fn existing_key(name: &str) -> CommandResult<KeyName> {
    KeyName::existing(name).ok_or_else(|| failed("nome de chave inválido"))
}

fn optional_secret(text: Option<String>) -> Option<Secret> {
    text.map(Secret::new).filter(|s| !s.expose().is_empty())
}
