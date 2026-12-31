//! Este computador como servidor: quem pode entrar, quem entrou, e se ele aceita conexões.

use std::path::Path;
use std::sync::{Arc, Mutex};

use sshm_domain::authorized_keys::{PublicLineError, check_line};
use sshm_domain::this_computer::{Address, connect_command};
use thiserror::Error;

use crate::lock;
use crate::ports::{
    AdminTask, Administrator, AuthorizedKey, Firewall, Incoming, Inspection, LocalServer,
    ProcessId, ServerError, ServerStatus,
};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuthorizeError {
    #[error(transparent)]
    Line(#[from] PublicLineError),
    #[error(transparent)]
    Server(#[from] ServerError),
}

/// Onde outro computador encontra este.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrance {
    pub address: Address,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    pub status: ServerStatus,
    pub entrances: Vec<Entrance>,
    /// `None` se elas só podem ser vistas com permissão, ainda não dada.
    pub keys: Option<Result<Vec<AuthorizedKey>, ServerError>>,
}

pub struct ThisComputer {
    server: Arc<dyn LocalServer>,
    administrator: Arc<dyn Administrator>,
    /// O que o administrador viu por último.
    seen: Mutex<Option<Inspection>>,
}

impl ThisComputer {
    pub fn new(server: Arc<dyn LocalServer>, administrator: Arc<dyn Administrator>) -> Self {
        Self {
            server,
            administrator,
            seen: Mutex::new(None),
        }
    }

    pub fn overview(&self) -> Result<Overview, ServerError> {
        let mut status = self.server.status()?;
        let seen = lock(&self.seen).clone();
        let keys = if status.keys_protected {
            seen.as_ref().and_then(|s| s.keys.clone()).map(Ok)
        } else {
            Some(self.server.keys())
        };
        if let Some(seen) = seen {
            status.passwords = status.passwords.or(seen.passwords);
            if status.firewall == Firewall::Unknown {
                status.firewall = seen.firewall;
            }
        }
        let user = self.server.user();
        let port = status.ports.first().copied().unwrap_or(22);
        let entrances = self.server.addresses().into_iter().map(|address| Entrance {
            command: connect_command(&user, address.ip, port),
            address,
        });
        Ok(Overview {
            entrances: entrances.collect(),
            status,
            keys,
        })
    }

    /// Das conexões mais antigas às mais novas.
    pub fn incoming(&self) -> Result<Vec<Incoming>, ServerError> {
        let mut found = self.server.incoming()?;
        found.sort_by_key(|c| (c.id.started, c.id.pid));
        Ok(found)
    }

    pub fn end(&self, id: ProcessId) -> Result<(), ServerError> {
        self.server
            .end(id)
            .or_else(|e| self.as_administrator(e, AdminTask::End(id)))
    }

    /// Autoriza a chave que o usuário colou.
    pub fn authorize(&self, text: &str) -> Result<(), AuthorizeError> {
        let line = check_line(text)?;
        let done = self.server.authorize(line);
        Ok(done.or_else(|e| self.as_administrator(e, AdminTask::Authorize(line.to_owned())))?)
    }

    /// A chave de um arquivo `.pub`, para o usuário conferir antes de autorizar.
    pub fn read_public(&self, path: &Path) -> Result<String, AuthorizeError> {
        let text = self.server.read_public(path)?;
        Ok(check_line(&text)?.to_owned())
    }

    pub fn revoke(&self, line: &str) -> Result<(), ServerError> {
        let done = self.server.revoke(line);
        done.or_else(|e| self.as_administrator(e, AdminTask::Revoke(line.to_owned())))
    }

    pub fn inspect(&self) -> Result<(), ServerError> {
        self.administer(AdminTask::Inspect)
    }

    pub fn turn_on(&self) -> Result<(), ServerError> {
        self.administer(AdminTask::TurnOn)
    }

    pub fn turn_off(&self) -> Result<(), ServerError> {
        self.administer(AdminTask::TurnOff)
    }

    /// Permite ou bloqueia a entrada por senha, em todas as contas do computador.
    pub fn set_passwords(&self, allowed: bool) -> Result<(), ServerError> {
        // Sem uma chave, ninguém mais entraria. As protegidas são conferidas pelo administrador.
        if !allowed
            && !self.server.status()?.keys_protected
            && self.server.keys()?.iter().all(|k| k.limited)
        {
            return Err(ServerError::NoKey);
        }
        self.administer(AdminTask::SetPasswords(allowed))
    }

    fn as_administrator(&self, error: ServerError, task: AdminTask) -> Result<(), ServerError> {
        match error {
            ServerError::Protected => self.administer(task),
            other => Err(other),
        }
    }

    fn administer(&self, task: AdminTask) -> Result<(), ServerError> {
        let name = name_of(&task);
        match self.administrator.perform(task) {
            Ok(inspection) => {
                log::info!("este computador: {name}");
                *lock(&self.seen) = Some(inspection);
                Ok(())
            }
            Err(error) => {
                // As mensagens do sistema podem citar arquivos e contas.
                log::warn!(
                    "este computador: {name} não foi concluído ({})",
                    reason(&error)
                );
                Err(error)
            }
        }
    }
}

fn name_of(task: &AdminTask) -> &'static str {
    match task {
        AdminTask::Inspect => "consulta com permissão",
        AdminTask::TurnOn => "ligar o servidor",
        AdminTask::TurnOff => "desligar o servidor",
        AdminTask::SetPasswords(true) => "permitir senhas",
        AdminTask::SetPasswords(false) => "bloquear senhas",
        AdminTask::Authorize(_) => "autorizar uma chave",
        AdminTask::Revoke(_) => "remover uma chave",
        AdminTask::End(_) => "encerrar uma conexão",
    }
}

fn reason(error: &ServerError) -> &'static str {
    match error {
        ServerError::Cancelled => "sem permissão",
        ServerError::Denied => "permissão negada",
        ServerError::NoPrompt { .. } => "sem como pedir a senha",
        ServerError::Install(_) => "instalação",
        ServerError::Config(_) => "configuração recusada",
        ServerError::NoKey => "sem chave autorizada",
        ServerError::Gone => "conexão já encerrada",
        _ => "falha do sistema",
    }
}

#[cfg(test)]
#[path = "this_computer_tests.rs"]
mod tests;
