use std::sync::Arc;

use sshm_application::connections::Connections;
use sshm_application::ports::{EndReason, TerminalSink};
use sshm_application::terminal_sessions::{SessionId, TerminalSessions};
use sshm_domain::terminal::TerminalSize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};

use super::{CommandError, CommandResult};

/// A saída segue como bytes puros; só os avisos sobre a sessão vão como JSON.
struct ChannelSink(Channel<InvokeResponseBody>);

impl TerminalSink for ChannelSink {
    fn output(&self, data: Vec<u8>) {
        // Falha aqui significa que a janela fechou; a sessão é encerrada por outro caminho.
        let _ = self.0.send(InvokeResponseBody::Raw(data));
    }

    fn refused(&self) {
        let _ = self
            .0
            .send(InvokeResponseBody::Json(r#"{"refused":true}"#.to_owned()));
    }

    fn ended(&self, reason: EndReason) {
        let json = match reason {
            EndReason::Exited(code) => format!(r#"{{"exitCode":{code},"lost":false}}"#),
            EndReason::Closed => r#"{"exitCode":null,"lost":false}"#.to_owned(),
            EndReason::Lost => r#"{"exitCode":null,"lost":true}"#.to_owned(),
        };
        let _ = self.0.send(InvokeResponseBody::Json(json));
    }
}

#[tauri::command]
pub async fn terminal_open(
    sessions: State<'_, Arc<TerminalSessions>>,
    host: String,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
) -> CommandResult<SessionId> {
    let sink = Arc::new(ChannelSink(output));
    Ok(sessions
        .open(&host, TerminalSize::new(cols, rows), sink)
        .await?)
}

/// Refaz uma sessão que caiu, sem perguntar nada. `Unavailable` diz que vale tentar mais tarde.
#[tauri::command]
pub async fn terminal_reopen(
    sessions: State<'_, Arc<TerminalSessions>>,
    host: String,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
) -> CommandResult<SessionId> {
    let sink = Arc::new(ChannelSink(output));
    let size = TerminalSize::new(cols, rows);
    sessions.reopen(&host, size, sink).await.map_err(|error| {
        if error.may_pass() {
            CommandError::Unavailable {
                message: error.to_string(),
            }
        } else {
            error.into()
        }
    })
}

/// Terminal do próprio computador.
#[tauri::command]
pub async fn terminal_open_local(
    sessions: State<'_, Arc<TerminalSessions>>,
    cols: u16,
    rows: u16,
    output: Channel<InvokeResponseBody>,
) -> CommandResult<SessionId> {
    let sink = Arc::new(ChannelSink(output));
    Ok(sessions
        .open_local(TerminalSize::new(cols, rows), sink)
        .await?)
}

#[tauri::command]
pub async fn terminal_write(
    sessions: State<'_, Arc<TerminalSessions>>,
    id: SessionId,
    data: String,
) -> CommandResult<()> {
    Ok(sessions.write(id, data.into_bytes()).await?)
}

#[tauri::command]
pub async fn terminal_resize(
    sessions: State<'_, Arc<TerminalSessions>>,
    id: SessionId,
    cols: u16,
    rows: u16,
) -> CommandResult<()> {
    Ok(sessions.resize(id, TerminalSize::new(cols, rows)).await?)
}

#[tauri::command]
pub fn terminal_ack(sessions: State<'_, Arc<TerminalSessions>>, id: SessionId, bytes: usize) {
    sessions.acknowledge(id, bytes);
}

#[tauri::command]
pub async fn terminal_close(
    sessions: State<'_, Arc<TerminalSessions>>,
    id: SessionId,
) -> CommandResult<()> {
    sessions.close(id).await;
    Ok(())
}

/// Registra a identidade que o usuário confirmou. `replace` troca uma já conhecida.
#[tauri::command(async)]
pub fn server_trust(
    connections: State<'_, Arc<Connections>>,
    host: String,
    fingerprint: String,
    replace: bool,
) -> CommandResult<()> {
    Ok(connections.trust(&host, &fingerprint, replace)?)
}
