use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use sshm_domain::host::{Host, HostAuth, HostId};
use sshm_domain::key::KeyName;
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::{IdentityVerdict, ServerKey, judge};
use sshm_domain::target::{Endpoint, TargetError};
use sshm_domain::text::server_text;
use thiserror::Error;

use crate::ports::{
    Answer, ChallengePrompt, ConnectError, Credentials, HostRepository, IdentityGate, KeyStore,
    KeyStoreError, Login, Question, SecretId, ServerKeyStore, SshConnection, SshConnector,
    StoreError, UserInterface,
};
use crate::secrets::Secrets;
use crate::{blocking, lock, log_name};

/// Limites do que o servidor pode escrever em uma pergunta.
const MAX_TITLE: usize = 200;
const MAX_MESSAGE: usize = 2000;

#[derive(Debug, Error)]
pub enum OpenError {
    #[error("primeira conexão com este servidor: confirme a identidade")]
    UnknownServer { presented: ServerKey },
    #[error("a identidade deste servidor mudou")]
    ServerChanged {
        presented: ServerKey,
        recorded: Vec<ServerKey>,
    },
    #[error(
        "o servidor apresentou uma chave marcada como revogada no known_hosts, e a conexão foi recusada"
    )]
    ServerRevoked,
    #[error("este host não existe mais")]
    HostNotFound,
    /// Ao reconectar sem o usuário por perto, nada é perguntado.
    #[error("para entrar de novo, é preciso digitar a senha ou o código")]
    NeedsUser,
    #[error(transparent)]
    Target(#[from] TargetError),
    #[error(transparent)]
    Key(#[from] KeyStoreError),
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl OpenError {
    /// A falha é de rede e pode passar sozinha. As demais só se resolvem com o usuário, e insistir em
    /// uma senha recusada poderia bloquear a conta dele.
    pub fn may_pass(&self) -> bool {
        use ConnectError::{Protocol, TimedOut, Unreachable};
        matches!(self, Self::Connect(Unreachable(_) | TimedOut | Protocol(_)))
    }
}

#[derive(Debug, Error)]
pub enum TrustError {
    #[error("a chave confirmada não é a que o servidor apresentou")]
    NotPresented,
    #[error(transparent)]
    Target(#[from] TargetError),
    #[error("este host não existe mais")]
    HostNotFound,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Abre conexões com hosts cadastrados, cuidando da identidade do servidor e das credenciais.
pub struct Connections {
    connector: Arc<dyn SshConnector>,
    server_keys: Arc<dyn ServerKeyStore>,
    hosts: Arc<dyn HostRepository>,
    keys: Arc<dyn KeyStore>,
    secrets: Secrets,
    ui: Arc<dyn UserInterface>,
    /// Identidades recusadas à espera da decisão do usuário.
    awaiting_trust: Mutex<HashMap<Endpoint, (IdentityVerdict, ServerKey)>>,
}

impl Connections {
    pub fn new(
        connector: Arc<dyn SshConnector>,
        server_keys: Arc<dyn ServerKeyStore>,
        hosts: Arc<dyn HostRepository>,
        keys: Arc<dyn KeyStore>,
        secrets: Secrets,
        ui: Arc<dyn UserInterface>,
    ) -> Self {
        Self {
            connector,
            server_keys,
            hosts,
            keys,
            secrets,
            ui,
            awaiting_trust: Mutex::default(),
        }
    }

    pub async fn connect(&self, id: &HostId) -> Result<(Host, Box<dyn SshConnection>), OpenError> {
        let host = self.hosts.get(id)?.ok_or(OpenError::HostNotFound)?;
        let connection = self.connect_with(&host, &host.details.auth).await?;
        Ok((host, connection))
    }

    /// Refaz uma conexão que caiu, sem perguntar nada ao usuário, que pode nem estar por perto.
    pub async fn reconnect(
        &self,
        id: &HostId,
    ) -> Result<(Host, Box<dyn SshConnection>), OpenError> {
        let host = self.hosts.get(id)?.ok_or(OpenError::HostNotFound)?;
        let result = self.establish(&host, &host.details.auth, None).await;
        let connection = noted(&host, result)?;
        Ok((host, connection))
    }

    /// Conecta com uma forma de entrar diferente da cadastrada.
    pub async fn connect_with(
        &self,
        host: &Host,
        auth: &HostAuth,
    ) -> Result<Box<dyn SshConnection>, OpenError> {
        let ui = Some(self.ui.as_ref());
        noted(host, self.establish(host, auth, ui).await)
    }

    async fn establish(
        &self,
        host: &Host,
        auth: &HostAuth,
        ui: Option<&dyn UserInterface>,
    ) -> Result<Box<dyn SshConnection>, OpenError> {
        let target = host.target()?;
        let endpoint = target.endpoint();
        let recorded = self.server_keys.recorded(endpoint)?;
        let revoked = self.server_keys.revoked(endpoint)?;
        let algorithms: Vec<String> = recorded.iter().map(|k| k.algorithm.clone()).collect();
        let (login, key) = self.login(auth).await?;

        let refused: Arc<Mutex<Option<(IdentityVerdict, ServerKey)>>> = Arc::default();
        let gate: IdentityGate = {
            let (recorded, refused) = (recorded.clone(), Arc::clone(&refused));
            Arc::new(move |presented| {
                let verdict = if presented.is_one_of(&revoked) {
                    IdentityVerdict::Revoked
                } else {
                    judge(presented, &recorded)
                };
                if verdict == IdentityVerdict::Trusted {
                    return true;
                }
                *lock(&refused) = Some((verdict, presented.clone()));
                false
            })
        };
        let applies = self.password_applies(host)?;
        let credentials = HostCredentials {
            host,
            applies,
            hosts: self.hosts.as_ref(),
            key,
            secrets: &self.secrets,
            ui,
            unanswered: Mutex::default(),
            to_remember: Mutex::default(),
        };

        let result = self
            .connector
            .connect(&target, &login, &algorithms, gate, &credentials)
            .await;
        // A recusa de identidade vale mais que o erro genérico que ela provoca na conexão.
        if let Some((verdict, presented)) = lock(&refused).take() {
            // Sem nada à espera, `trust` também a recusa.
            if verdict == IdentityVerdict::Revoked {
                lock(&self.awaiting_trust).remove(endpoint);
                return Err(OpenError::ServerRevoked);
            }
            lock(&self.awaiting_trust)
                .insert(endpoint.clone(), (verdict.clone(), presented.clone()));
            return Err(match verdict {
                IdentityVerdict::Changed => OpenError::ServerChanged {
                    presented,
                    recorded,
                },
                _ => OpenError::UnknownServer { presented },
            });
        }
        if let Some(reason) = lock(&credentials.unanswered).take() {
            return Err(reason);
        }
        let connection = result?;
        credentials.remember().await;
        Ok(connection)
    }

    /// Se a senha guardada é deste destino. Um endereço trocado pode ser de outra máquina.
    fn password_applies(&self, host: &Host) -> Result<bool, StoreError> {
        let login = self.hosts.password_login(&host.id)?;
        Ok(login.is_none_or(|login| login == host.details.login()))
    }

    async fn login(&self, auth: &HostAuth) -> Result<(Login, Option<KeyIdentity>), OpenError> {
        let HostAuth::Key(name) = auth else {
            return Ok((Login::Password, None));
        };
        let (keys, wanted) = (Arc::clone(&self.keys), name.clone());
        let info = blocking(move || keys.get(&wanted)).await?;
        let identity = KeyIdentity {
            name: name.clone(),
            secret: passphrase_id(name, info.public.as_ref().map(|p| p.fingerprint.as_str())),
        };
        Ok((Login::Key(self.keys.path(name)), Some(identity)))
    }

    /// Registra a identidade que o usuário confirmou. Só aceita a chave que o próprio servidor
    /// apresentou na última tentativa, e a troca de uma identidade conhecida exige `replace`.
    pub fn trust(&self, id: &HostId, fingerprint: &str, replace: bool) -> Result<(), TrustError> {
        let host = self.hosts.get(id)?.ok_or(TrustError::HostNotFound)?;
        let target = host.target()?;
        let endpoint = target.endpoint();
        let mut awaiting = lock(&self.awaiting_trust);
        let (verdict, key) = awaiting
            .get(endpoint)
            .filter(|(_, k)| k.fingerprint == fingerprint)
            .ok_or(TrustError::NotPresented)?;
        match (verdict, replace) {
            (IdentityVerdict::Changed, true) => self.server_keys.replace(endpoint, key)?,
            (IdentityVerdict::Changed, false) => return Err(TrustError::NotPresented),
            _ => self.server_keys.trust(endpoint, key)?,
        }
        awaiting.remove(endpoint);
        Ok(())
    }
}

/// Anota no diagnóstico como a conexão terminou.
fn noted<T>(host: &Host, result: Result<T, OpenError>) -> Result<T, OpenError> {
    let name = log_name(&host.details.name);
    match &result {
        Ok(_) => log::info!("conexão com {name}: aberta"),
        Err(OpenError::Connect(ConnectError::Cancelled)) => {
            log::info!("conexão com {name}: cancelada");
        }
        Err(error) => log::warn!("conexão com {name}: {error}"),
    }
    result
}

/// Onde fica a passphrase de uma chave.
pub(crate) fn passphrase_id(name: &KeyName, fingerprint: Option<&str>) -> SecretId {
    SecretId::KeyPassphrase(fingerprint.unwrap_or(name.as_str()).to_owned())
}

struct KeyIdentity {
    name: KeyName,
    secret: SecretId,
}

/// Busca credenciais no cofre e, na falta delas, com o usuário.
struct HostCredentials<'a> {
    host: &'a Host,
    /// A senha guardada é deste destino.
    applies: bool,
    hosts: &'a dyn HostRepository,
    key: Option<KeyIdentity>,
    secrets: &'a Secrets,
    /// `None` ao reconectar: não há a quem perguntar.
    ui: Option<&'a dyn UserInterface>,
    /// Por que faltou uma resposta, sem ter a quem perguntar.
    unanswered: Mutex<Option<OpenError>>,
    /// Respostas a guardar, mas só depois que o servidor as aceitar.
    to_remember: Mutex<HashMap<SecretId, Secret>>,
}

impl HostCredentials<'_> {
    async fn obtain(&self, id: SecretId, retry: bool, question: Question) -> Option<Secret> {
        let applies = self.applies || !matches!(id, SecretId::HostPassword(_));
        if !retry && applies {
            let saved = match self.ui {
                Some(_) => self.secrets.get(id.clone()).await,
                None => self
                    .secrets
                    .get_quietly(id.clone())
                    .await
                    .map_err(Into::into),
            };
            // Um cofre com defeito não impede de conectar: a senha é pedida na hora.
            match saved {
                Ok(Some(saved)) => return Some(saved),
                Ok(None) => {}
                Err(error) => log::warn!("cofre: {error}"),
            }
        }
        let answer = self.ask(question).await?;
        let secret = answer.values.into_iter().next()?;
        let mut to_remember = lock(&self.to_remember);
        if answer.remember {
            to_remember.insert(id, secret.clone());
        } else {
            to_remember.remove(&id);
        }
        Some(secret)
    }

    async fn ask(&self, question: Question) -> Option<Answer> {
        let Some(ui) = self.ui else {
            *lock(&self.unanswered) = Some(OpenError::NeedsUser);
            return None;
        };
        ui.ask(question).await
    }

    async fn remember(self) {
        let accepted = std::mem::take(&mut *lock(&self.to_remember));
        for (id, secret) in accepted {
            let is_password = matches!(id, SecretId::HostPassword(_));
            // Falha ao guardar não derruba uma conexão que deu certo; a senha será pedida de novo.
            if let Err(error) = self.secrets.set(id, secret).await {
                log::warn!("cofre: {error}");
            } else if is_password
                && let Err(error) = self
                    .hosts
                    .set_password_login(&self.host.id, &self.host.details.login())
            {
                log::warn!("destino da senha: {error}");
            }
        }
    }
}

#[async_trait]
impl Credentials for HostCredentials<'_> {
    async fn password(&self, retry: bool) -> Option<Secret> {
        let id = SecretId::HostPassword(self.host.id.clone());
        let host = self.host.label().to_owned();
        self.obtain(id, retry, Question::Password { host, retry })
            .await
    }

    async fn passphrase(&self, retry: bool) -> Option<Secret> {
        let key = self.key.as_ref()?;
        let question = Question::Passphrase {
            key: key.name.as_str().to_owned(),
            retry,
        };
        self.obtain(key.secret.clone(), retry, question).await
    }

    async fn answers(
        &self,
        title: String,
        instructions: String,
        prompts: Vec<ChallengePrompt>,
    ) -> Option<Vec<Secret>> {
        let expected = prompts.len();
        let question = Question::Challenge {
            host: self.host.label().to_owned(),
            title: server_text(&title, MAX_TITLE),
            instructions: server_text(&instructions, MAX_MESSAGE),
            prompts: prompts
                .into_iter()
                .map(|p| ChallengePrompt {
                    text: server_text(&p.text, MAX_MESSAGE),
                    ..p
                })
                .collect(),
        };
        // Códigos de verificação valem uma vez só; nunca vão para o cofre.
        let answer = self.ask(question).await?;
        (answer.values.len() == expected).then_some(answer.values)
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
