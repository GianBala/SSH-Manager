//! Implementações em memória das portas, para testar os casos de uso.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use sshm_domain::files::{Entry, EntryKind, join, normalize, parent};
use sshm_domain::host::{Host, HostAuth, HostDraft, HostId};
use sshm_domain::key::{KeyInfo, KeyKind, KeyName, PublicKeyInfo};
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::server_identity::ServerKey;
use sshm_domain::snippet::{Snippet, SnippetDraft};
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use sshm_domain::tunnel::{Destination, Tunnel, TunnelDraft};
use tokio::sync::mpsc;

use crate::connections::Connections;
use crate::edits::EditStatus;
use crate::files::Files;
use crate::lock;
use crate::ports::*;
use crate::secrets::Secrets;
use crate::terminal_sessions::{SessionId, TerminalSessions};
use crate::transfers::{TransferStatus, Transfers};
use crate::tunnels::TunnelStatus;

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
        snippet: None,
        folder: String::new(),
    }
}

// -------------------------------------------------------------- dados salvos

#[derive(Default)]
pub struct MemoryServerKeys(
    Mutex<HashMap<Endpoint, Vec<ServerKey>>>,
    pub Mutex<Vec<String>>,
);

impl ServerKeyStore for MemoryServerKeys {
    fn recorded(&self, endpoint: &Endpoint) -> Result<Vec<ServerKey>, StoreError> {
        Ok(lock(&self.0).get(endpoint).cloned().unwrap_or_default())
    }
    fn revoked(&self, _: &Endpoint) -> Result<Vec<String>, StoreError> {
        Ok(lock(&self.1).clone())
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
    password_logins: Mutex<HashMap<HostId, String>>,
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
            favorites: Vec::new(),
        };
        hosts.push(host.clone());
        Ok(host)
    }
    fn update(&self, id: &HostId, details: &HostDraft) -> Result<bool, StoreError> {
        Ok(self.change(id, |h| h.details = details.clone()))
    }
    fn remove(&self, id: &HostId) -> Result<Option<Host>, StoreError> {
        let mut hosts = lock(&self.hosts);
        lock(&self.password_logins).remove(id);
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
    fn password_login(&self, id: &HostId) -> Result<Option<String>, StoreError> {
        Ok(lock(&self.password_logins).get(id).cloned())
    }
    fn set_password_login(&self, id: &HostId, login: &str) -> Result<(), StoreError> {
        lock(&self.password_logins).insert(id.clone(), login.into());
        Ok(())
    }
    fn set_favorites(&self, id: &HostId, folders: &[String]) -> Result<bool, StoreError> {
        Ok(self.change(id, |h| h.favorites = folders.to_vec()))
    }
    fn set_key(&self, id: &HostId, key: &KeyName) -> Result<(), StoreError> {
        self.change(id, |h| h.details.auth = HostAuth::Key(key.clone()));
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

/// Um `~/.ssh/config` com este texto.
pub struct Config(pub &'static str);

impl SshConfigSource for Config {
    fn read(&self) -> Result<String, StoreError> {
        Ok(self.0.into())
    }
    fn default_user(&self) -> String {
        "eu".into()
    }
}

/// Imita uma tabela em que cada item tem identificador e detalhes.
macro_rules! memory_table {
    ($table:ident, $port:ident, $item:ident, $draft:ty, $prefix:literal $(+ $flag:ident)? $(, $more:item)*) => {
        #[derive(Default)]
        pub struct $table(Mutex<Vec<$item>>);

        impl $port for $table {
            fn list(&self) -> Result<Vec<$item>, StoreError> {
                Ok(lock(&self.0).clone())
            }
            $($more)*
            fn insert(&self, details: &$draft) -> Result<$item, StoreError> {
                let mut items = lock(&self.0);
                let item = $item {
                    id: format!("{}{}", $prefix, items.len()),
                    details: details.clone(),
                    $($flag: false,)?
                };
                items.push(item.clone());
                Ok(item)
            }
            fn update(&self, id: &String, details: &$draft) -> Result<bool, StoreError> {
                let mut items = lock(&self.0);
                let found = items.iter_mut().find(|i| i.id == *id);
                Ok(found
                    .map(|i| {
                        i.details = details.clone();
                        $(i.$flag = false;)?
                    })
                    .is_some())
            }
            fn remove(&self, id: &String) -> Result<Option<$item>, StoreError> {
                let mut items = lock(&self.0);
                let at = items.iter().position(|i| i.id == *id);
                Ok(at.map(|i| items.remove(i)))
            }
            fn restore(&self, item: &$item) -> Result<(), StoreError> {
                lock(&self.0).push(item.clone());
                Ok(())
            }
        }
    };
}
memory_table!(
    MemorySnippets,
    SnippetRepository,
    Snippet,
    SnippetDraft,
    "s"
);
memory_table!(
    MemoryTunnels,
    TunnelRepository,
    Tunnel,
    TunnelDraft,
    "t" + acknowledged,
    fn get(&self, id: &String) -> Result<Option<Tunnel>, StoreError> {
        Ok(lock(&self.0).iter().find(|t| t.id == *id).cloned())
    },
    fn acknowledge(&self, id: &String) -> Result<bool, StoreError> {
        let mut tunnels = lock(&self.0);
        let found = tunnels.iter_mut().find(|t| t.id == *id);
        Ok(found.map(|t| t.acknowledged = true).is_some())
    }
);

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
    fn text(&self, name: &KeyName) -> Result<Secret, KeyStoreError> {
        let info = self.get(name)?;
        Ok(Secret::new(info.public.map_or(String::new(), |p| p.line)))
    }
    fn restore(
        &self,
        name: &KeyName,
        private: &Secret,
        _: Option<&str>,
    ) -> Result<(), KeyStoreError> {
        if self.get(name).is_ok() {
            return Err(KeyStoreError::AlreadyExists(name.clone()));
        }
        self.add(name.as_str());
        let mut keys = lock(&self.0);
        let public = keys.last_mut().and_then(|k| k.public.as_mut()).unwrap();
        public.line = private.expose().into();
        Ok(())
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
    /// Operação que falha: "ler" ou "apagar".
    pub fails_to: Mutex<Option<&'static str>>,
}

impl MemoryVault {
    pub fn open() -> Self {
        Self {
            secrets: Mutex::default(),
            fails_to: Mutex::default(),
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

impl MemoryVault {
    fn fail_to(&self, operation: &str) -> Result<(), VaultError> {
        match *lock(&self.fails_to) {
            Some(broken) if broken == operation => Err(VaultError::Failed("sem acesso".into())),
            _ => Ok(()),
        }
    }
}

impl SecretVault for MemoryVault {
    fn get(&self, id: &SecretId) -> Result<Option<Secret>, VaultError> {
        self.check()?;
        self.fail_to("ler")?;
        Ok(lock(&self.secrets).get(id).cloned())
    }
    fn set(&self, id: &SecretId, secret: &Secret) -> Result<(), VaultError> {
        self.check()?;
        lock(&self.secrets).insert(id.clone(), secret.clone());
        Ok(())
    }
    fn delete(&self, id: &SecretId) -> Result<(), VaultError> {
        self.check()?;
        self.fail_to("apagar")?;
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
    transfers: Mutex<Vec<TransferStatus>>,
    edits: Mutex<Vec<EditStatus>>,
    tunnels: Mutex<Vec<TunnelStatus>>,
}

impl FakeUser {
    pub fn will_answer(&self, values: &[&str], remember: bool) {
        let values = values.iter().map(|v| Secret::new(*v)).collect();
        lock(&self.answers).push_back(Answer { values, remember });
    }
    pub fn asked(&self) -> Vec<Question> {
        lock(&self.asked).clone()
    }
    pub fn transfers(&self) -> Vec<TransferStatus> {
        lock(&self.transfers).clone()
    }
    pub fn tunnels(&self) -> Vec<TunnelStatus> {
        lock(&self.tunnels).clone()
    }
    pub fn edits(&self) -> Vec<EditStatus> {
        lock(&self.edits).clone()
    }
}

#[async_trait]
impl UserInterface for FakeUser {
    async fn ask(&self, question: Question) -> Option<Answer> {
        lock(&self.asked).push(question);
        lock(&self.answers).pop_front()
    }
    fn hosts_changed(&self) {}
    fn transfer_changed(&self, transfer: TransferStatus) {
        lock(&self.transfers).push(transfer);
    }
    fn tunnel_changed(&self, tunnel: TunnelStatus) {
        lock(&self.tunnels).push(tunnel);
    }
    fn edit_changed(&self, edit: EditStatus) {
        lock(&self.edits).push(edit);
    }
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
    /// O que acontece enquanto o servidor executa um comando.
    pub during_command: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    pub files: Arc<MemoryFiles>,
    /// Os arquivos de outros servidores, pelo endereço.
    pub elsewhere: Mutex<HashMap<String, Arc<MemoryFiles>>>,
    /// Aceita só um canal em cada conexão.
    pub one_channel: bool,
    /// A conexão caiu.
    pub down: AtomicBool,
    /// O servidor avisou antes de encerrar a conexão.
    pub dismissed: AtomicBool,
    /// Ninguém responde a uma conexão nova.
    pub unreachable: AtomicBool,
    /// Nega o terminal, como a uma chave limitada aos arquivos.
    pub no_terminal: AtomicBool,
    pub software: Mutex<&'static str>,
    pub remote: RemotePorts,
}

/// As portas que o servidor abre a pedido do aplicativo.
#[derive(Default)]
pub struct RemotePorts {
    /// O servidor recusa abri-las, sem dizer por quê.
    pub refused: AtomicBool,
    /// Outro programa do servidor já usa todas.
    pub busy: AtomicBool,
    /// O servidor as abre para a rede, ignorando o que foi pedido.
    pub exposed: AtomicBool,
    /// Não deixa conferir quem as alcança.
    pub unverifiable: AtomicBool,
    /// Quem está em uma porta aberta, para o teste ligar nela.
    pub arrivals: Mutex<Option<mpsc::UnboundedSender<tokio::io::DuplexStream>>>,
    /// Não aceita o sinal de que a conexão é de um túnel.
    pub unmarkable: AtomicBool,
    /// Alguém encerrou o túnel pelo servidor.
    pub ended: tokio::sync::Notify,
}

struct FakeArrivals(mpsc::UnboundedReceiver<tokio::io::DuplexStream>);

#[async_trait]
impl PortListener for FakeArrivals {
    async fn accept(&mut self) -> Box<dyn Stream> {
        match self.0.recv().await {
            Some(stream) => Box::new(stream),
            None => std::future::pending().await,
        }
    }
}

#[async_trait]
impl SshConnector for Arc<FakeServer> {
    async fn connect(
        &self,
        target: &Target,
        login: &Login,
        _: &[String],
        gate: IdentityGate,
        credentials: &dyn Credentials,
    ) -> Result<Box<dyn SshConnection>, ConnectError> {
        if self.unreachable.load(Ordering::Relaxed) {
            return Err(ConnectError::Unreachable("ninguém".into()));
        }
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
        let elsewhere = lock(&self.elsewhere)
            .get(target.endpoint().address())
            .cloned();
        let files = elsewhere.unwrap_or_else(|| Arc::clone(&self.files));
        Ok(Box::new(FakeConnection(Arc::clone(self), files)))
    }
}

struct FakeConnection(Arc<FakeServer>, Arc<MemoryFiles>);

#[async_trait]
impl SshConnection for FakeConnection {
    async fn open_shell(&self, _: TerminalSize) -> Result<Shell, ConnectError> {
        Ok(Shell {
            input: Box::new(FakeInput(Arc::clone(&self.0.written))),
            output: Box::new(FakeOutput(lock(&self.0.events).take().unwrap())),
            refused: self.0.no_terminal.load(Ordering::Relaxed),
        })
    }
    async fn run(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ConnectError> {
        let input = String::from_utf8(input.to_vec()).unwrap();
        lock(&self.0.commands).push((command.into(), input));
        if let Some(meanwhile) = lock(&self.0.during_command).take() {
            meanwhile();
        }
        match lock(&self.0.command_answer).clone() {
            Some((status, text)) => Ok(CommandOutput {
                status: Some(status),
                stdout: text.into_bytes(),
            }),
            None => Err(ConnectError::Protocol("canal recusado".into())),
        }
    }
    async fn open_files(&self) -> Result<Arc<dyn FileSystem>, ConnectError> {
        // Com um só canal por conexão, o terminal da primeira já o ocupou.
        if self.0.one_channel && *lock(&self.0.logins) == 1 {
            return Err(ConnectError::Protocol("canal recusado".into()));
        }
        Ok(Arc::new(Arc::clone(&self.1)))
    }
    async fn listen(&self, _: u16) -> Result<Box<dyn PortListener>, ListenError> {
        let remote = &self.0.remote;
        if remote.refused.load(Ordering::Relaxed) || remote.busy.load(Ordering::Relaxed) {
            return Err(ListenError::Refused);
        }
        let (sender, receiver) = mpsc::unbounded_channel();
        *lock(&remote.arrivals) = Some(sender);
        Ok(Box::new(FakeArrivals(receiver)))
    }
    async fn open_direct(&self, to: &Destination) -> Result<Box<dyn Stream>, ForwardError> {
        let remote = &self.0.remote;
        match (to.address(), to.port()) {
            // O endereço que só existe para conferir o alcance de uma porta.
            ("127.0.0.2", _) if remote.unverifiable.load(Ordering::Relaxed) => {
                return Err(ForwardError::Prohibited);
            }
            ("127.0.0.2", 22) => return Ok(Box::new(tokio::io::duplex(1).0)),
            ("127.0.0.2", _) if remote.exposed.load(Ordering::Relaxed) => {
                let (near, far) = tokio::io::duplex(1024);
                lock(&remote.arrivals).as_ref().unwrap().send(far).unwrap();
                return Ok(Box::new(near));
            }
            ("localhost", 8080) if remote.busy.load(Ordering::Relaxed) => {
                return Ok(Box::new(tokio::io::duplex(1).0));
            }
            _ => {}
        }
        match to.port() {
            5432 => {}
            22 => return Err(ForwardError::Prohibited),
            1 => std::future::pending().await,
            _ => return Err(ForwardError::Unreachable),
        }
        // Um serviço que devolve o que recebe.
        let (near, far) = tokio::io::duplex(1024);
        tokio::spawn(async move {
            let (mut input, mut output) = tokio::io::split(far);
            let _ = tokio::io::copy(&mut input, &mut output).await;
        });
        Ok(Box::new(near))
    }
    async fn mark_tunnel(&self) -> bool {
        if self.0.remote.unmarkable.load(Ordering::Relaxed) {
            return false;
        }
        self.0.remote.ended.notified().await;
        true
    }
    fn software(&self) -> &str {
        *lock(&self.0.software)
    }
    fn is_closed(&self) -> bool {
        self.0.down.load(Ordering::Relaxed)
    }
    fn closed_by_server(&self) -> bool {
        self.0.dismissed.load(Ordering::Relaxed)
    }
    async fn disconnect(&self) {}
}

// ------------------------------------------------------------------- arquivos

#[derive(Clone)]
pub enum Node {
    Folder,
    File(String, u64),
    Link(String),
}

/// Disco em memória, com caminhos do Unix.
#[derive(Default)]
pub struct MemoryFiles {
    pub nodes: Mutex<BTreeMap<String, Node>>,
    pub modes: Mutex<BTreeMap<String, u32>>,
    pub denied: Mutex<Vec<String>>,
    /// Tamanhos que o servidor informa, diferentes dos verdadeiros.
    pub claims: Mutex<BTreeMap<String, u64>>,
    /// Escritos como vindos de um servidor.
    pub downloaded: Mutex<Vec<String>>,
    /// Imita o Windows, onde `A` e `a` são o mesmo arquivo.
    pub ignores_case: bool,
    /// Leituras ficam paradas, para dar tempo de cancelar.
    pub stuck: AtomicBool,
    /// Uma gravação só termina depois deste aviso.
    pub finish_when: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// Listar uma pasta não termina nunca.
    pub slow: AtomicBool,
    clock: AtomicU64,
}

impl MemoryFiles {
    pub fn deny(&self, path: &str) {
        lock(&self.denied).push(path.to_owned());
    }
    pub fn set(&self, path: &str, mode: u32) {
        lock(&self.modes).insert(path.to_owned(), mode);
    }
    pub fn mode_of(&self, path: &str) -> Option<u32> {
        lock(&self.modes).get(path).copied()
    }
    /// Caminhos terminados em `/` são pastas; conteúdos que começam com `->` são links.
    pub fn fill(&self, entries: &[(&str, &str)]) {
        for (path, content) in entries {
            let node = match content.strip_prefix("->") {
                Some(target) => Node::Link(target.to_owned()),
                None if path.ends_with('/') => Node::Folder,
                None => Node::File((*content).to_owned(), self.tick()),
            };
            lock(&self.nodes).insert(normalize(path), node);
        }
    }
    fn tick(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed)
    }
    pub fn text(&self, path: &str) -> Option<String> {
        match lock(&self.nodes).get(path) {
            Some(Node::File(text, _)) => Some(text.clone()),
            _ => None,
        }
    }
    pub fn paths(&self) -> Vec<String> {
        lock(&self.nodes).keys().cloned().collect()
    }
    fn check(&self, path: &str) -> Result<(), FileError> {
        if lock(&self.denied).iter().any(|p| p == path) {
            return Err(FileError::Denied);
        }
        Ok(())
    }
    fn describe(&self, path: &str, follow: bool) -> Result<Entry, FileError> {
        let nodes = lock(&self.nodes);
        let own = nodes.get(path).ok_or(FileError::NotFound)?;
        let link = matches!(own, Node::Link(_));
        let node = match own {
            Node::Link(target) => nodes.get(target),
            node => Some(node),
        };
        if follow && node.is_none() {
            return Err(FileError::NotFound);
        }
        let (kind, size, modified) = match node {
            Some(Node::Folder) => (EntryKind::Folder, 0, None),
            Some(Node::File(text, time)) => (EntryKind::File, text.len() as u64, Some(*time)),
            _ => (EntryKind::Other, 0, None),
        };
        Ok(Entry {
            name: path.rsplit('/').next().unwrap().to_owned(),
            kind,
            link,
            size: lock(&self.claims).get(path).copied().unwrap_or(size),
            modified,
            mode: lock(&self.modes).get(path).copied(),
            hidden: false,
        })
    }
}

#[async_trait]
impl FileSystem for Arc<MemoryFiles> {
    async fn resolve(&self, path: &str) -> Result<String, FileError> {
        Ok(normalize(&path.replacen('~', "/casa", 1)))
    }
    async fn list(&self, path: &str) -> Result<Vec<Entry>, FileError> {
        if self.slow.load(Ordering::Relaxed) {
            std::future::pending::<()>().await;
        }
        self.check(path)?;
        if path != "/" && self.describe(path, true)?.kind != EntryKind::Folder {
            return Err(FileError::Other("não é uma pasta".into()));
        }
        let inside: Vec<_> = self
            .paths()
            .into_iter()
            .filter(|p| parent(p).as_deref() == Some(path))
            .collect();
        inside.iter().map(|p| self.describe(p, false)).collect()
    }
    async fn stat(&self, path: &str) -> Result<Entry, FileError> {
        self.describe(path, true)
    }
    async fn inspect(&self, path: &str) -> Result<Entry, FileError> {
        self.describe(path, false)
    }
    async fn create_folder(&self, path: &str) -> Result<(), FileError> {
        if self.describe(path, false).is_ok() {
            return Err(FileError::AlreadyExists);
        }
        lock(&self.nodes).insert(path.to_owned(), Node::Folder);
        Ok(())
    }
    async fn rename(&self, from: &str, to: &str) -> Result<(), FileError> {
        if self.describe(to, false).is_ok() {
            return Err(FileError::AlreadyExists);
        }
        let mut nodes = lock(&self.nodes);
        let node = nodes.remove(from).ok_or(FileError::NotFound)?;
        nodes.insert(to.to_owned(), node);
        Ok(())
    }
    async fn remove_file(&self, path: &str) -> Result<(), FileError> {
        self.check(path)?;
        let removed = lock(&self.nodes).remove(path);
        assert!(!matches!(removed, Some(Node::Folder)), "é uma pasta");
        removed.map(|_| ()).ok_or(FileError::NotFound)
    }
    async fn remove_folder(&self, path: &str) -> Result<(), FileError> {
        if !self.list(path).await?.is_empty() {
            return Err(FileError::Other("a pasta não está vazia".into()));
        }
        lock(&self.nodes).remove(path);
        Ok(())
    }
    async fn set_mode(&self, path: &str, mode: u32) -> Result<(), FileError> {
        lock(&self.modes).insert(path.to_owned(), mode);
        Ok(())
    }
    async fn read(&self, path: &str) -> Result<Box<dyn FileReader>, FileError> {
        self.check(path)?;
        let path = match lock(&self.nodes).get(path) {
            Some(Node::Link(target)) => target.clone(),
            _ => path.to_owned(),
        };
        let text = self.text(&path).ok_or(FileError::NotFound)?;
        Ok(Box::new(MemoryReader {
            data: Some(text.into_bytes()).filter(|d| !d.is_empty()),
            stuck: self.stuck.load(Ordering::Relaxed),
        }))
    }
    async fn write(
        &self,
        path: &str,
        attributes: &Attributes,
    ) -> Result<Box<dyn FileWriter>, FileError> {
        self.check(path)?;
        if attributes.downloaded {
            lock(&self.downloaded).push(path.to_owned());
        }
        Ok(Box::new(MemoryWriter {
            files: Arc::clone(self),
            path: path.to_owned(),
            data: Vec::new(),
        }))
    }
    fn join(&self, folder: &str, name: &str) -> String {
        join(folder, name)
    }
    fn parent(&self, path: &str) -> Option<String> {
        parent(path)
    }
    fn adapt_name(&self, name: &str) -> String {
        name.replace(['/', ':'], "_")
    }
    fn ignores_case(&self) -> bool {
        self.ignores_case
    }
}

struct MemoryReader {
    data: Option<Vec<u8>>,
    stuck: bool,
}

#[async_trait]
impl FileReader for MemoryReader {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, FileError> {
        if self.stuck {
            std::future::pending::<()>().await;
        }
        Ok(self.data.take())
    }
}

struct MemoryWriter {
    files: Arc<MemoryFiles>,
    path: String,
    data: Vec<u8>,
}

#[async_trait]
impl FileWriter for MemoryWriter {
    async fn write(&mut self, data: &[u8]) -> Result<(), FileError> {
        self.data.extend(data);
        Ok(())
    }
    async fn finish(self: Box<Self>) -> Result<(), FileError> {
        let wait = lock(&self.files.finish_when).clone();
        if let Some(wait) = wait {
            wait.notified().await;
        }
        let text = String::from_utf8(self.data).unwrap();
        self.files.fill(&[(&self.path, &text)]);
        Ok(())
    }
    async fn discard(self: Box<Self>) {}
}

/// Como um arquivo foi aberto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    With,
    ByDefault,
    AsText,
}

#[derive(Default)]
pub struct FakePrograms {
    pub opened: Mutex<Vec<String>>,
    pub how: Mutex<Vec<Opened>>,
    pub missing: AtomicBool,
}

impl FakePrograms {
    fn record(&self, file: &Path, how: Opened) -> Result<(), OpenFileError> {
        if self.missing.load(Ordering::Relaxed) {
            return Err(OpenFileError::ProgramMissing);
        }
        lock(&self.opened).push(file.to_string_lossy().into_owned());
        lock(&self.how).push(how);
        Ok(())
    }
}

impl Programs for Arc<FakePrograms> {
    fn list(&self, _: &[String]) -> ProgramList {
        ProgramList::default()
    }
    fn open_with(&self, file: &Path, _: &Path) -> Result<(), OpenFileError> {
        self.record(file, Opened::With)
    }
    fn open_by_default(&self, file: &Path) -> Result<(), OpenFileError> {
        self.record(file, Opened::ByDefault)
    }
    fn open_as_text(&self, file: &Path) -> Result<(), OpenFileError> {
        self.record(file, Opened::AsText)
    }
}

#[async_trait]
impl LocalShell for Arc<FakeServer> {
    async fn open(&self, _: TerminalSize) -> Result<Shell, LocalShellError> {
        let events = lock(&self.events).take();
        Ok(Shell {
            input: Box::new(FakeInput(Arc::clone(&self.written))),
            output: Box::new(FakeOutput(
                events.ok_or_else(|| LocalShellError("sem shell".into()))?,
            )),
            refused: false,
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
        Self::on(Arc::default(), false)
    }

    fn on(files: Arc<MemoryFiles>, one_channel: bool) -> Self {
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
            during_command: Mutex::default(),
            files,
            elsewhere: Mutex::default(),
            one_channel,
            down: AtomicBool::new(false),
            dismissed: AtomicBool::new(false),
            unreachable: AtomicBool::new(false),
            no_terminal: AtomicBool::new(false),
            software: Mutex::new("SSH-2.0-OpenSSH_10.0"),
            remote: RemotePorts::default(),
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
        Self::new().trusted()
    }

    fn trusted(self) -> Self {
        let world = self;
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
        self.save_password_of(&self.host, password);
    }

    pub fn save_password_of(&self, host: &HostId, password: &str) {
        let id = SecretId::HostPassword(host.clone());
        self.vault.set(&id, &Secret::new(password)).unwrap();
    }

    pub fn saved_host(&self) -> Host {
        self.hosts.get(&self.host).unwrap().unwrap()
    }

    pub fn mark_os(&self, os: Os) {
        self.hosts.set_os(&self.host, os).unwrap();
    }

    pub fn logins(&self) -> u32 {
        *lock(&self.server.logins)
    }
}

/// Uma sessão aberta e os arquivos dos dois lados.
pub struct Remote {
    pub world: World,
    pub there: Arc<MemoryFiles>,
    pub local: Arc<MemoryFiles>,
    pub sessions: Arc<TerminalSessions>,
    pub files: Arc<Files>,
    pub transfers: Transfers,
    pub session: SessionId,
}

struct NoScreen;

impl TerminalSink for NoScreen {
    fn output(&self, _: Vec<u8>) {}
    fn refused(&self) {}
    fn ended(&self, _: EndReason) {}
}

impl Remote {
    pub async fn with(there: &[(&str, &str)]) -> Self {
        Self::between(there, MemoryFiles::default(), false).await
    }

    pub async fn one_channel(there: &[(&str, &str)]) -> Self {
        Self::between(there, MemoryFiles::default(), true).await
    }

    pub async fn between(there: &[(&str, &str)], local: MemoryFiles, one_channel: bool) -> Self {
        let remote = Arc::new(MemoryFiles::default());
        remote.fill(there);
        let world = World::on(Arc::clone(&remote), one_channel).trusted();
        let sessions = Arc::new(TerminalSessions::new(
            Arc::clone(&world.connections),
            Arc::new(Arc::clone(&world.server)),
            Arc::clone(&world.hosts) as _,
            Arc::clone(&world.user) as _,
        ));
        let size = TerminalSize::new(80, 24);
        let session = sessions.open(&world.host, size, Arc::new(NoScreen)).await;
        let local = Arc::new(local);
        let files = Arc::new(Files::new(
            Arc::clone(&sessions),
            Arc::new(Arc::clone(&local)),
        ));
        Self {
            transfers: Transfers::new(Arc::clone(&files), Arc::clone(&world.user) as _),
            there: remote,
            local,
            files,
            session: session.unwrap(),
            sessions,
            world,
        }
    }
}
