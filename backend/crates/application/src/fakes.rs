//! Implementações em memória das portas, para testar os casos de uso.
#![allow(clippy::unwrap_used)]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::key::{KeyInfo, KeyKind, KeyName, PublicKeyInfo};
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use tokio::sync::mpsc;

use crate::connections::Connections;
use crate::lock;
use crate::ports::*;
use crate::secrets::Secrets;

pub fn server_key(fingerprint: &str) -> ServerKey {
    ServerKey {
        algorithm: "ssh-ed25519".into(),
        fingerprint: fingerprint.into(),
        encoded: format!("ssh-ed25519 {fingerprint}"),
    }
}

pub fn key_name(name: &str) -> KeyName {
    KeyName::new(name).unwrap()
}

pub fn draft(address: &str) -> HostDraft {
    HostDraft {
        name: address.into(),
        group: String::new(),
        address: address.into(),
        port: 22,
        user: "deploy".into(),
        auth: HostAuth::Password,
    }
}

// -------------------------------------------------------------- dados salvos

#[derive(Default)]
pub struct MemoryServerKeys(Mutex<HashMap<Endpoint, Vec<ServerKey>>>);

impl ServerKeyStore for MemoryServerKeys {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError> {
        Ok(lock(&self.0).get(endpoint).cloned().unwrap_or_default())
    }
    fn trust(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError> {
        lock(&self.0)
            .entry(endpoint.clone())
            .or_default()
            .push(key.clone());
        Ok(())
    }
    fn replace(&self, endpoint: &Endpoint, key: &ServerKey) -> Result<(), StoreError> {
        lock(&self.0).insert(endpoint.clone(), vec![key.clone()]);
        Ok(())
    }
}

#[derive(Default)]
pub struct MemoryHosts {
    hosts: Mutex<Vec<Host>>,
    pub broken: Mutex<bool>,
}

impl MemoryHosts {
    fn change(&self, id: &HostId, change: impl FnOnce(&mut Host)) -> bool {
        let mut hosts = lock(&self.hosts);
        hosts.iter_mut().find(|h| h.id == *id).map(change).is_some()
    }
}

impl HostRepository for MemoryHosts {
    fn list(&self) -> Result<Vec<Host>, StoreError> {
        Ok(lock(&self.hosts).clone())
    }
    fn get(&self, id: &HostId) -> Result<Option<Host>, StoreError> {
        Ok(lock(&self.hosts).iter().find(|h| h.id == *id).cloned())
    }
    fn insert(&self, details: &HostDraft) -> Result<Host, StoreError> {
        let mut hosts = lock(&self.hosts);
        let host = Host {
            id: format!("h{}", hosts.len()),
            details: details.clone(),
            os: None,
            last_connected: None,
        };
        hosts.push(host.clone());
        Ok(host)
    }
    fn update(&self, id: &HostId, details: &HostDraft) -> Result<bool, StoreError> {
        Ok(self.change(id, |h| h.details = details.clone()))
    }
    fn remove(&self, id: &HostId) -> Result<Option<Host>, StoreError> {
        let mut hosts = lock(&self.hosts);
        let at = hosts.iter().position(|h| h.id == *id);
        Ok(at.map(|i| hosts.remove(i)))
    }
    fn restore(&self, host: &Host) -> Result<(), StoreError> {
        lock(&self.hosts).push(host.clone());
        Ok(())
    }
    fn set_os(&self, id: &HostId, os: Os) -> Result<(), StoreError> {
        self.change(id, |h| h.os = Some(os));
        Ok(())
    }
    fn record_connection(&self, id: &HostId) -> Result<(), StoreError> {
        self.change(id, |h| h.last_connected = Some(1));
        Ok(())
    }
    fn change_key(&self, old: &KeyName, new: Option<&KeyName>) -> Result<(), StoreError> {
        if *lock(&self.broken) {
            return Err(StoreError("disco cheio".into()));
        }
        for host in lock(&self.hosts).iter_mut() {
            if host.details.auth == HostAuth::Key(old.clone()) {
                host.details.auth = new.cloned().map_or(HostAuth::Password, HostAuth::Key);
            }
        }
        Ok(())
    }
}

// -------------------------------------------------------------------- chaves

#[derive(Default)]
pub struct MemoryKeys(pub Mutex<Vec<KeyInfo>>);

impl MemoryKeys {
    pub fn add(&self, name: &str) {
        lock(&self.0).push(KeyInfo {
            name: key_name(name),
            kind: "Ed25519".into(),
            encrypted: true,
            public: Some(PublicKeyInfo {
                fingerprint: format!("SHA256:{name}"),
                line: format!("ssh-ed25519 AAAA{name} {name}"),
            }),
            created: None,
        });
    }
}

impl KeyStore for MemoryKeys {
    fn list(&self) -> Result<Vec<KeyInfo>, KeyStoreError> {
        Ok(lock(&self.0).clone())
    }
    fn get(&self, name: &KeyName) -> Result<KeyInfo, KeyStoreError> {
        let keys = lock(&self.0);
        let found = keys.iter().find(|k| k.name == *name).cloned();
        found.ok_or_else(|| KeyStoreError::NotFound(name.clone()))
    }
    fn path(&self, name: &KeyName) -> PathBuf {
        Path::new("/ssh").join(name.as_str())
    }
    fn generate(
        &self,
        name: &KeyName,
        _: KeyKind,
        _: Option<&Secret>,
    ) -> Result<KeyInfo, KeyStoreError> {
        self.add(name.as_str());
        self.get(name)
    }
    fn import(
        &self,
        _: &Path,
        name: &KeyName,
        _: Option<&Secret>,
    ) -> Result<KeyInfo, KeyStoreError> {
        self.add(name.as_str());
        self.get(name)
    }
    fn rename(&self, old: &KeyName, new: &KeyName) -> Result<(), KeyStoreError> {
        let mut keys = lock(&self.0);
        let key = keys.iter_mut().find(|k| k.name == *old);
        key.ok_or_else(|| KeyStoreError::NotFound(old.clone()))?
            .name = new.clone();
        Ok(())
    }
    fn delete(&self, name: &KeyName) -> Result<(), KeyStoreError> {
        lock(&self.0).retain(|k| k.name != *name);
        Ok(())
    }
    fn find(&self, identity_file: &str) -> Option<KeyName> {
        let name = KeyName::existing(identity_file.strip_prefix("~/.ssh/")?)?;
        self.get(&name).ok().map(|k| k.name)
    }
}

// ------------------------------------------------------------------ segredos

pub struct MemoryVault {
    secrets: Mutex<HashMap<SecretId, Secret>>,
    /// Senha mestra que falta informar.
    locked_by: Mutex<Option<String>>,
}

impl MemoryVault {
    pub fn open() -> Self {
        Self {
            secrets: Mutex::default(),
            locked_by: Mutex::new(None),
        }
    }
    pub fn locked(master: &str) -> Self {
        let vault = Self::open();
        *lock(&vault.locked_by) = Some(master.into());
        vault
    }
    fn check(&self) -> Result<(), VaultError> {
        match *lock(&self.locked_by) {
            Some(_) => Err(VaultError::Locked { create: false }),
            None => Ok(()),
        }
    }
    pub fn peek(&self, id: &SecretId) -> Option<String> {
        lock(&self.secrets).get(id).map(|s| s.expose().to_owned())
    }
}

impl SecretVault for MemoryVault {
    fn get(&self, id: &SecretId) -> Result<Option<Secret>, VaultError> {
        self.check()?;
        Ok(lock(&self.secrets).get(id).cloned())
    }
    fn set(&self, id: &SecretId, secret: &Secret) -> Result<(), VaultError> {
        self.check()?;
        lock(&self.secrets).insert(id.clone(), secret.clone());
        Ok(())
    }
    fn delete(&self, id: &SecretId) -> Result<(), VaultError> {
        self.check()?;
        lock(&self.secrets).remove(id);
        Ok(())
    }
    fn unlock(&self, master: &Secret) -> Result<(), VaultError> {
        let mut locked_by = lock(&self.locked_by);
        if locked_by.as_deref().is_some_and(|m| m != master.expose()) {
            return Err(VaultError::WrongMasterPassword);
        }
        *locked_by = None;
        Ok(())
    }
}

// ------------------------------------------------------------------- usuário

/// Usuário que dá as respostas combinadas e, sem nenhuma, cancela.
#[derive(Default)]
pub struct FakeUser {
    answers: Mutex<VecDeque<Answer>>,
    asked: Mutex<Vec<Question>>,
}

impl FakeUser {
    pub fn will_answer(&self, values: &[&str], remember: bool) {
        let values = values.iter().map(|v| Secret::new(*v)).collect();
        lock(&self.answers).push_back(Answer { values, remember });
    }
    pub fn asked(&self) -> Vec<Question> {
        lock(&self.asked).clone()
    }
}

#[async_trait]
impl UserInterface for FakeUser {
    async fn ask(&self, question: Question) -> Option<Answer> {
        lock(&self.asked).push(question);
        lock(&self.answers).pop_front()
    }
    fn hosts_changed(&self) {}
}

// ----------------------------------------------------------------------- SSH

/// Servidor falso: apresenta uma chave, confere credenciais e entrega o que o teste enviar.
pub struct FakeServer {
    pub key: Mutex<ServerKey>,
    pub password: String,
    /// Chaves aceitas, pelo caminho do arquivo.
    pub accepted_keys: Mutex<Vec<PathBuf>>,
    pub logins: Mutex<u32>,
    pub events: Mutex<Option<mpsc::UnboundedReceiver<ShellEvent>>>,
    pub written: Arc<Mutex<Vec<u8>>>,
    /// Respostas para comandos; `None` simula um servidor que recusa canais extras.
    pub command_answer: Mutex<Option<(u32, String)>>,
    pub commands: Arc<Mutex<Vec<(String, String)>>>,
}

#[async_trait]
impl SshConnector for Arc<FakeServer> {
    async fn connect(
        &self,
        _: &Target,
        login: &Login,
        _: &[String],
        gate: IdentityGate,
        credentials: &dyn Credentials,
    ) -> Result<Box<dyn SshConnection>, ConnectError> {
        if !gate(&lock(&self.key).clone()) {
            return Err(ConnectError::IdentityRejected);
        }
        match login {
            Login::Password => {
                let mut retry = false;
                loop {
                    let typed = credentials.password(retry).await;
                    if typed.ok_or(ConnectError::Cancelled)?.expose() == self.password {
                        break;
                    }
                    retry = true;
                }
            }
            Login::Key(path) => {
                credentials
                    .passphrase(false)
                    .await
                    .ok_or(ConnectError::Cancelled)?;
                if !lock(&self.accepted_keys).contains(path) {
                    return Err(ConnectError::AuthenticationFailed("esta chave"));
                }
            }
        }
        *lock(&self.logins) += 1;
        Ok(Box::new(FakeConnection(Arc::clone(self))))
    }
}

struct FakeConnection(Arc<FakeServer>);

#[async_trait]
impl SshConnection for FakeConnection {
    async fn open_shell(&self, _: TerminalSize) -> Result<Shell, ConnectError> {
        Ok(Shell {
            input: Box::new(FakeInput(Arc::clone(&self.0.written))),
            output: Box::new(FakeOutput(lock(&self.0.events).take().unwrap())),
        })
    }
    async fn run(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ConnectError> {
        let input = String::from_utf8(input.to_vec()).unwrap();
        lock(&self.0.commands).push((command.into(), input));
        match lock(&self.0.command_answer).clone() {
            Some((status, text)) => Ok(CommandOutput {
                status: Some(status),
                stdout: text.into_bytes(),
            }),
            None => Err(ConnectError::Protocol("canal recusado".into())),
        }
    }
    async fn disconnect(&self) {}
}

/// Terminal local que entrega os mesmos eventos do servidor falso.
#[async_trait]
impl LocalShell for Arc<FakeServer> {
    async fn open(&self, _: TerminalSize) -> Result<Shell, LocalShellError> {
        let events = lock(&self.events).take();
        Ok(Shell {
            input: Box::new(FakeInput(Arc::clone(&self.written))),
            output: Box::new(FakeOutput(
                events.ok_or_else(|| LocalShellError("sem shell".into()))?,
            )),
        })
    }
}

struct FakeInput(Arc<Mutex<Vec<u8>>>);

#[async_trait]
impl ShellInput for FakeInput {
    async fn write(&self, data: Vec<u8>) -> Result<(), SessionClosed> {
        lock(&self.0).extend(data);
        Ok(())
    }
    async fn resize(&self, _: TerminalSize) -> Result<(), SessionClosed> {
        Ok(())
    }
}

struct FakeOutput(mpsc::UnboundedReceiver<ShellEvent>);

#[async_trait]
impl ShellOutput for FakeOutput {
    async fn next(&mut self) -> Option<ShellEvent> {
        self.0.recv().await
    }
}

// ------------------------------------------------------------------ conjunto

/// Tudo ligado, com um host cadastrado que entra por senha.
pub struct World {
    pub server: Arc<FakeServer>,
    pub server_keys: Arc<MemoryServerKeys>,
    pub hosts: Arc<MemoryHosts>,
    pub keys: Arc<MemoryKeys>,
    pub vault: Arc<MemoryVault>,
    pub user: Arc<FakeUser>,
    pub secrets: Secrets,
    pub connections: Arc<Connections>,
    pub host: HostId,
    /// Envia a saída do terminal. Descarte para simular a queda da conexão.
    pub events: Option<mpsc::UnboundedSender<ShellEvent>>,
}

impl World {
    pub fn new() -> Self {
        let (sender, events) = mpsc::unbounded_channel();
        let server = Arc::new(FakeServer {
            key: Mutex::new(server_key("SHA256:real")),
            password: "certa".into(),
            accepted_keys: Mutex::default(),
            logins: Mutex::default(),
            events: Mutex::new(Some(events)),
            written: Arc::default(),
            command_answer: Mutex::default(),
            commands: Arc::default(),
        });
        let server_keys = Arc::new(MemoryServerKeys::default());
        let hosts = Arc::new(MemoryHosts::default());
        let keys = Arc::new(MemoryKeys::default());
        let vault = Arc::new(MemoryVault::open());
        let user = Arc::new(FakeUser::default());
        let secrets = Secrets::new(Arc::clone(&vault) as _, Arc::clone(&user) as _);
        let connections = Arc::new(Connections::new(
            Arc::new(Arc::clone(&server)),
            Arc::clone(&server_keys) as _,
            Arc::clone(&hosts) as _,
            Arc::clone(&keys) as _,
            secrets.clone(),
            Arc::clone(&user) as _,
        ));
        let host = hosts.insert(&draft("servidor")).unwrap().id;
        Self {
            server,
            server_keys,
            hosts,
            keys,
            vault,
            user,
            secrets,
            connections,
            host,
            events: Some(sender),
        }
    }

    /// Com o servidor já conhecido e a senha certa no cofre.
    pub fn ready() -> Self {
        let world = Self::new();
        world
            .server_keys
            .trust(&world.endpoint(), &server_key("SHA256:real"))
            .unwrap();
        world.save_password("certa");
        world
    }

    pub fn endpoint(&self) -> Endpoint {
        Endpoint::new("servidor", 22).unwrap()
    }

    pub fn password_id(&self) -> SecretId {
        SecretId::HostPassword(self.host.clone())
    }

    pub fn save_password(&self, password: &str) {
        self.vault
            .set(&self.password_id(), &Secret::new(password))
            .unwrap();
    }

    pub fn saved_host(&self) -> Host {
        self.hosts.get(&self.host).unwrap().unwrap()
    }

    pub fn logins(&self) -> u32 {
        *lock(&self.server.logins)
    }
}
