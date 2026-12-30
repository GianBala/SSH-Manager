//! Conversa iniciada pelo backend: perguntas ao usuário e avisos à tela.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use serde::Serialize;
use sshm_application::edits::EditStatus;
use sshm_application::ports::{Answer, Question, UserInterface};
use sshm_application::transfers::TransferStatus;
use sshm_application::tunnels::TunnelStatus;
use tauri::ipc::Channel;
use tokio::sync::oneshot;

use crate::commands::files::{EditDto, TransferDto};
use crate::commands::tunnels::TunnelStatusDto;

#[derive(Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ScreenEvent {
    HostsChanged,
    TransferChanged { transfer: TransferDto },
    EditChanged { edit: EditDto },
    TunnelChanged { status: TunnelStatusDto },
    Question { id: u64, question: QuestionDto },
}

#[derive(Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum QuestionDto {
    Password {
        host: String,
        retry: bool,
    },
    Passphrase {
        key: String,
        retry: bool,
    },
    Challenge {
        host: String,
        title: String,
        instructions: String,
        prompts: Vec<PromptDto>,
    },
    MasterPassword {
        create: bool,
        retry: bool,
    },
}

#[derive(Clone, Serialize)]
pub struct PromptDto {
    text: String,
    visible: bool,
}

impl From<Question> for QuestionDto {
    fn from(question: Question) -> Self {
        match question {
            Question::Password { host, retry } => Self::Password { host, retry },
            Question::Passphrase { key, retry } => Self::Passphrase { key, retry },
            Question::Challenge {
                host,
                title,
                instructions,
                prompts,
            } => Self::Challenge {
                host,
                title,
                instructions,
                prompts: prompts
                    .into_iter()
                    .map(|p| PromptDto {
                        text: p.text,
                        visible: p.visible,
                    })
                    .collect(),
            },
            Question::MasterPassword { create, retry } => Self::MasterPassword { create, retry },
        }
    }
}

#[derive(Default)]
struct State {
    channel: Option<Channel<ScreenEvent>>,
    next_id: u64,
    waiting: HashMap<u64, oneshot::Sender<Option<Answer>>>,
}

#[derive(Default)]
pub struct Screen(Mutex<State>);

impl Screen {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Chamado quando a tela carrega. Perguntas feitas a uma tela anterior são canceladas.
    pub fn attach(&self, channel: Channel<ScreenEvent>) {
        let mut state = self.state();
        state.channel = Some(channel);
        state.waiting.clear();
    }

    fn tell(&self, event: ScreenEvent) {
        if let Some(channel) = &self.state().channel {
            let _ = channel.send(event);
        }
    }

    pub fn answer(&self, id: u64, answer: Option<Answer>) {
        if let Some(waiting) = self.state().waiting.remove(&id) {
            // Falha só se quem perguntou já desistiu.
            let _ = waiting.send(answer);
        }
    }
}

#[async_trait]
impl UserInterface for Screen {
    async fn ask(&self, question: Question) -> Option<Answer> {
        let answer = {
            let mut state = self.state();
            state.next_id += 1;
            let id = state.next_id;
            let event = ScreenEvent::Question {
                id,
                question: question.into(),
            };
            state.channel.as_ref()?.send(event).ok()?;
            let (sender, answer) = oneshot::channel();
            state.waiting.insert(id, sender);
            answer
        };
        answer.await.ok().flatten()
    }

    fn hosts_changed(&self) {
        self.tell(ScreenEvent::HostsChanged);
    }

    fn transfer_changed(&self, transfer: TransferStatus) {
        let transfer = transfer.into();
        self.tell(ScreenEvent::TransferChanged { transfer });
    }

    fn tunnel_changed(&self, tunnel: TunnelStatus) {
        let status = tunnel.into();
        self.tell(ScreenEvent::TunnelChanged { status });
    }

    fn edit_changed(&self, edit: EditStatus) {
        let edit = edit.into();
        self.tell(ScreenEvent::EditChanged { edit });
    }
}
