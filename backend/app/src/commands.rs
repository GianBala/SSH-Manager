//! Tradução entre a tela e os casos de uso. Nenhuma regra de negócio mora aqui.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sshm_application::ports::{ConnectError, Credential, EndReason, TerminalSink};
use sshm_application::terminal_sessions::{OpenError, SessionId, TerminalSessions};
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequest {
    address: String,
    port: u16,
    user: String,
    credential: CredentialDto,
    cols: u16,
    rows: u16,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CredentialDto {
    Password {
        password: String,
    },
    KeyFile {
        path: String,
        passphrase: Option<String>,
    },
}

impl From<CredentialDto> for Credential {
    fn from(dto: CredentialDto) -> Self {
        match dto {
            CredentialDto::Password { password } => Self::Password(Secret::new(password)),
            CredentialDto::KeyFile { path, passphrase } => Self::KeyFile {
                path: path.into(),
                passphrase: passphrase.filter(|p| !p.is_empty()).map(Secret::new),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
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

/// Erro com um código estável para a tela decidir o que mostrar.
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
    AuthenticationFailed {
        message: String,
    },
    PassphraseRequired {
        message: String,
    },
    Failed {
        message: String,
    },
}

impl CommandError {
    fn failed(error: impl std::fmt::Display) -> Self {
        Self::Failed {
            message: error.to_string(),
        }
    }
}

impl From<OpenError> for CommandError {
    fn from(error: OpenError) -> Self {
        let message = error.to_string();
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
            OpenError::Connect(ConnectError::AuthenticationFailed) => {
                Self::AuthenticationFailed { message }
            }
            OpenError::Connect(ConnectError::PassphraseRequired) => {
                Self::PassphraseRequired { message }
            }
            _ => Self::Failed { message },
        }
    }
}

/// A saída segue como bytes puros; só o fim da sessão vai como JSON.
struct ChannelSink(Channel<InvokeResponseBody>);

impl TerminalSink for ChannelSink {
    fn output(&self, data: Vec<u8>) {
        // Falha aqui significa que a janela fechou; a sessão é encerrada por outro caminho.
        let _ = self.0.send(InvokeResponseBody::Raw(data));
    }

    fn ended(&self, reason: EndReason) {
        let json = match reason {
            EndReason::Exited(code) => format!(r#"{{"exitCode":{code}}}"#),
            EndReason::Lost => r#"{"exitCode":null}"#.to_owned(),
        };
        let _ = self.0.send(InvokeResponseBody::Json(json));
    }
}

#[tauri::command]
pub async fn terminal_open(
    sessions: State<'_, TerminalSessions>,
    request: OpenRequest,
    output: Channel<InvokeResponseBody>,
) -> Result<SessionId, CommandError> {
    let target =
        Target::new(&request.address, request.port, &request.user).map_err(CommandError::failed)?;
    let size = TerminalSize::new(request.cols, request.rows);
    let sink = Arc::new(ChannelSink(output));
    Ok(sessions
        .open(&target, &request.credential.into(), size, sink)
        .await?)
}

#[tauri::command]
pub async fn terminal_write(
    sessions: State<'_, TerminalSessions>,
    id: SessionId,
    data: String,
) -> Result<(), CommandError> {
    sessions
        .write(id, data.into_bytes())
        .await
        .map_err(CommandError::failed)
}

#[tauri::command]
pub async fn terminal_resize(
    sessions: State<'_, TerminalSessions>,
    id: SessionId,
    cols: u16,
    rows: u16,
) -> Result<(), CommandError> {
    sessions
        .resize(id, TerminalSize::new(cols, rows))
        .await
        .map_err(CommandError::failed)
}

#[tauri::command]
pub fn terminal_ack(sessions: State<'_, TerminalSessions>, id: SessionId, bytes: usize) {
    sessions.acknowledge(id, bytes);
}

#[tauri::command]
pub async fn terminal_close(
    sessions: State<'_, TerminalSessions>,
    id: SessionId,
) -> Result<(), CommandError> {
    sessions.close(id).await;
    Ok(())
}

#[tauri::command]
pub fn server_trust(
    sessions: State<'_, TerminalSessions>,
    address: String,
    port: u16,
    fingerprint: String,
) -> Result<(), CommandError> {
    let endpoint = Endpoint::new(&address, port).map_err(CommandError::failed)?;
    sessions
        .trust(&endpoint, &fingerprint)
        .map_err(CommandError::failed)
}
