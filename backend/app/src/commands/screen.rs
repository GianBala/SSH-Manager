use std::sync::Arc;

use sshm_application::ports::Answer;
use sshm_application::terminal_sessions::TerminalSessions;
use sshm_domain::secret::Secret;
use tauri::State;
use tauri::ipc::Channel;

use super::CommandResult;
use crate::screen::{Screen, ScreenEvent};

/// A tela acabou de carregar. O que uma tela anterior tinha aberto não é mais de ninguém.
#[tauri::command]
pub async fn screen_attach(
    screen: State<'_, Arc<Screen>>,
    sessions: State<'_, TerminalSessions>,
    events: Channel<ScreenEvent>,
) -> CommandResult<()> {
    screen.attach(events);
    sessions.close_all().await;
    Ok(())
}

/// `values` ausente significa que o usuário cancelou.
#[tauri::command]
pub fn question_answer(
    screen: State<'_, Arc<Screen>>,
    id: u64,
    values: Option<Vec<String>>,
    remember: bool,
) {
    let answer = values.map(|values| Answer {
        values: values.into_iter().map(Secret::new).collect(),
        remember,
    });
    screen.answer(id, answer);
}
