use std::sync::Arc;

use sshm_application::ports::Answer;
use sshm_domain::secret::Secret;
use tauri::State;
use tauri::ipc::Channel;

use crate::screen::{Screen, ScreenEvent};

#[tauri::command]
pub fn screen_attach(screen: State<'_, Arc<Screen>>, events: Channel<ScreenEvent>) {
    screen.attach(events);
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
