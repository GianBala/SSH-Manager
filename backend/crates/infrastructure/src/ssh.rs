use std::borrow::Cow;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use russh::client::{self, AuthResult, DisconnectReason, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{
    Channel, ChannelMsg, ChannelOpenFailure, ChannelReadHalf, ChannelWriteHalf, Disconnect,
    MethodKind, MethodSet, Preferred, Sig,
};
use sshm_application::ports::{
    ChallengePrompt, CommandOutput, ConnectError, Credentials, FileSystem, ForwardError,
    IdentityGate, ListenError, Login, PortListener, SessionClosed, Shell, ShellEvent, ShellInput,
    ShellOutput, SshConnection, SshConnector, Stream,
};
use sshm_domain::target::{Endpoint, Target};
use sshm_domain::terminal::TerminalSize;
use sshm_domain::tunnel::Destination;
use tokio::sync::mpsc;

use crate::known_hosts::describe;
use crate::sftp::{Leftovers, Sftp};
use crate::ssh_directory::{UnlockError, unlock};
use crate::tunnel_mark::{self, End, Mark};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Espera por cada resposta do servidor. O tempo que o usuário leva para digitar não conta.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
/// Espera pelo começo da conversa sobre arquivos.
const FILES_TIMEOUT: Duration = Duration::from_secs(10);
/// Espera pelo servidor soltar uma porta. Sem resposta, encerrar a conexão também a solta.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(2);
/// Ligações que podem esperar para ser atendidas. As demais são recusadas.
const MAX_WAITING: usize = 64;
const MAX_ATTEMPTS: usize = 3;
/// Pedidos que um servidor pode fazer até deixar entrar. Dá para errar a senha e o código três vezes
/// e ainda trocar uma senha vencida; mais que isso é um servidor que não pretende parar.
const MAX_REQUESTS: usize = 30;
/// Limite da saída guardada de um comando auxiliar.
const MAX_OUTPUT: usize = 64 * 1024;

/// Conexões SSH feitas com a biblioteca russh.
#[derive(Default)]
pub struct RusshConnector {
    /// Por usuário e servidor.
    leftovers: Mutex<HashMap<(String, Endpoint), Leftovers>>,
}

struct Client {
    gate: IdentityGate,
    /// Como o servidor se apresentou.
    software: Arc<OnceLock<String>>,
    /// O servidor avisou que estava encerrando a conexão.
    dismissed: Arc<AtomicBool>,
    published: Published,
}

/// A porta que o servidor abriu a pedido do aplicativo, e para onde vai o que chega por ela.
type Publication = Option<(u16, mpsc::Sender<Box<dyn Stream>>)>;
type Published = Arc<Mutex<Publication>>;

/// O endereço pedido ao servidor, que só ele próprio alcança.
const SERVER_ONLY: &str = "localhost";

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // Certificados não são pedidos na negociação, então aqui chega sempre uma chave comum.
        let key = describe(&server_key.public_key()).map_err(russh::keys::Error::from)?;
        Ok((self.gate)(&key))
    }

    async fn kex_done(
        &mut self,
        _: Option<&[u8]>,
        _: &russh::Names,
        session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        self.software
            .get_or_init(|| String::from_utf8_lossy(session.remote_sshid()).into_owned());
        Ok(())
    }

    /// Só entra o que chega pela porta pedida. Sem `accept`, a ligação é recusada.
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<client::Msg>,
        _: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: client::ChannelOpenHandle,
        _: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let published = self
            .published
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some((_, arriving)) = published.filter(|(asked, _)| u32::from(*asked) == port)
            && let Ok(place) = arriving.try_reserve()
        {
            reply.accept().await;
            place.send(Box::new(channel.into_stream()));
        }
        Ok(())
    }

    async fn disconnected(
        &mut self,
        reason: DisconnectReason<Self::Error>,
    ) -> Result<(), Self::Error> {
        match reason {
            DisconnectReason::ReceivedDisconnect(_) => {
                self.dismissed.store(true, Ordering::Relaxed);
                Ok(())
            }
            DisconnectReason::Error(error) => Err(error),
        }
    }
}

fn config(known_algorithms: &[String]) -> client::Config {
    let mut preferred = Preferred::DEFAULT;
    let mut keys = preferred.key.to_vec();
    // `false` ordena antes de `true`; a ordem original se mantém dentro de cada grupo.
    keys.sort_by_key(|a| !known_algorithms.iter().any(|k| same_family(k, a.as_str())));
    preferred.key = Cow::Owned(keys);
    let mut config = client::Config::default();
    config.preferred = preferred;
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.keepalive_max = 3;
    config.nodelay = true;
    config
}

/// `rsa-sha2-256` e `rsa-sha2-512` são assinaturas feitas com uma chave `ssh-rsa`.
fn same_family(recorded: &str, offered: &str) -> bool {
    recorded == offered || (recorded == "ssh-rsa" && offered.starts_with("rsa-sha2-"))
}

/// Explica as falhas de rede comuns; as demais ficam com o texto do sistema.
fn io_reason(error: &std::io::Error) -> String {
    use std::io::ErrorKind;
    let reason = match error.kind() {
        ErrorKind::ConnectionRefused => "nada responde neste endereço e porta",
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable => "não há rota até ele",
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::UnexpectedEof => {
            "a conexão foi interrompida"
        }
        ErrorKind::TimedOut => "ele não respondeu a tempo",
        _ => return error.to_string(),
    };
    reason.into()
}

fn failed(error: russh::Error) -> ConnectError {
    match error {
        russh::Error::UnknownKey => ConnectError::IdentityRejected,
        russh::Error::IO(e) => ConnectError::Unreachable(io_reason(&e)),
        russh::Error::ConnectionTimeout | russh::Error::KeepaliveTimeout => ConnectError::TimedOut,
        russh::Error::Disconnect | russh::Error::HUP | russh::Error::SendError => {
            ConnectError::Protocol("o servidor encerrou a conexão".into())
        }
        e => ConnectError::Protocol(e.to_string()),
    }
}

async fn reply<T>(
    waiting: impl Future<Output = Result<T, russh::Error>>,
) -> Result<T, ConnectError> {
    tokio::time::timeout(REPLY_TIMEOUT, waiting)
        .await
        .map_err(|_| ConnectError::TimedOut)?
        .map_err(failed)
}

/// Resultado de um fator de autenticação.
enum Step {
    Accepted,
    /// Aceito, mas o servidor exige mais um fator, por um destes métodos.
    NextFactor(MethodSet),
}

struct Authentication<'a> {
    handle: &'a mut Handle<Client>,
    user: &'a str,
    credentials: &'a dyn Credentials,
    /// Quantos pedidos o servidor já fez, somando todos os fatores.
    requests: usize,
}

impl Authentication<'_> {
    fn count_request(&mut self) -> Result<(), ConnectError> {
        self.requests += 1;
        if self.requests > MAX_REQUESTS {
            let reason = "o servidor fez perguntas demais sem deixar entrar";
            return Err(ConnectError::Protocol(reason.into()));
        }
        Ok(())
    }

    async fn run(&mut self, login: &Login) -> Result<(), ConnectError> {
        // Como no OpenSSH, a primeira tentativa sem credencial descobre os métodos aceitos.
        let methods = match reply(self.handle.authenticate_none(self.user)).await? {
            AuthResult::Success => return Ok(()),
            AuthResult::Failure {
                remaining_methods, ..
            } => remaining_methods,
        };
        let mut step = match login {
            Login::Key(path) => self.with_key(path, &methods).await?,
            Login::Password => self.with_password(&methods).await?,
        };
        // Segundo fator, como um código de verificação depois da chave.
        while let Step::NextFactor(methods) = step {
            step = self.with_password(&methods).await?;
        }
        Ok(())
    }

    async fn with_key(&mut self, path: &Path, methods: &MethodSet) -> Result<Step, ConnectError> {
        if !methods.contains(&MethodKind::PublicKey) {
            return Err(ConnectError::MethodNotAccepted("chave"));
        }
        let key = self.load_key(path).await?;
        let hash = if key.algorithm().is_rsa() {
            reply(self.handle.best_supported_rsa_hash())
                .await?
                .flatten()
        } else {
            None
        };
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
        match reply(self.handle.authenticate_publickey(self.user, key)).await? {
            AuthResult::Success => Ok(Step::Accepted),
            AuthResult::Failure {
                partial_success: true,
                remaining_methods,
            } => Ok(Step::NextFactor(remaining_methods)),
            AuthResult::Failure { .. } => Err(ConnectError::AuthenticationFailed("esta chave")),
        }
    }

    async fn load_key(&self, path: &Path) -> Result<PrivateKey, ConnectError> {
        let unreadable = |e: String| ConnectError::KeyUnreadable(e);
        let text = tokio::fs::read_to_string(path)
            .await
            .map_err(|e| unreadable(e.to_string()))?;
        let text = Arc::new(zeroize::Zeroizing::new(text));
        let mut passphrase = None;
        for attempt in 0..=MAX_ATTEMPTS {
            // Abrir uma chave protegida é lento de propósito; não pode travar as outras sessões.
            let content = Arc::clone(&text);
            let opened = tokio::task::spawn_blocking(move || unlock(&content, passphrase.as_ref()))
                .await
                .map_err(|e| unreadable(e.to_string()))?;
            match opened {
                Ok(key) => return Ok(key),
                Err(UnlockError::Unreadable(e)) => return Err(unreadable(e)),
                Err(UnlockError::Passphrase) if attempt == MAX_ATTEMPTS => break,
                Err(UnlockError::Passphrase) => {
                    let typed = self.credentials.passphrase(attempt > 0).await;
                    passphrase = Some(typed.ok_or(ConnectError::Cancelled)?);
                }
            }
        }
        Err(unreadable("passphrase incorreta".into()))
    }

    async fn with_password(&mut self, methods: &MethodSet) -> Result<Step, ConnectError> {
        // Um servidor com PAM pode oferecer só o desafio, mesmo que ele seja uma simples senha.
        let direct = methods.contains(&MethodKind::Password);
        if !direct && !methods.contains(&MethodKind::KeyboardInteractive) {
            return Err(ConnectError::MethodNotAccepted("senha"));
        }
        for attempt in 0..MAX_ATTEMPTS {
            self.count_request()?;
            let result = if direct {
                let password = self.credentials.password(attempt > 0).await;
                let password = password.ok_or(ConnectError::Cancelled)?;
                reply(
                    self.handle
                        .authenticate_password(self.user, password.expose()),
                )
                .await?
            } else {
                self.answer_challenge(attempt > 0).await?
            };
            match result {
                AuthResult::Success => return Ok(Step::Accepted),
                AuthResult::Failure {
                    partial_success: true,
                    remaining_methods,
                } => return Ok(Step::NextFactor(remaining_methods)),
                AuthResult::Failure { .. } => {}
            }
        }
        Err(ConnectError::AuthenticationFailed("a senha"))
    }

    async fn answer_challenge(&mut self, retry: bool) -> Result<AuthResult, ConnectError> {
        let start = self
            .handle
            .authenticate_keyboard_interactive_start(self.user, None);
        let mut response = reply(start).await?;
        let mut password_used = false;
        loop {
            let (title, instructions, prompts) = match response {
                KeyboardInteractiveAuthResponse::Success => return Ok(AuthResult::Success),
                KeyboardInteractiveAuthResponse::Failure {
                    remaining_methods,
                    partial_success,
                } => {
                    return Ok(AuthResult::Failure {
                        remaining_methods,
                        partial_success,
                    });
                }
                KeyboardInteractiveAuthResponse::InfoRequest {
                    name,
                    instructions,
                    prompts,
                } => (name, instructions, prompts),
            };
            self.count_request()?;
            let answers = match prompts.as_slice() {
                [] => Vec::new(),
                // Pedido de senha comum: pode vir do cofre, como na autenticação por senha.
                [only] if !only.echo && !password_used && asks_password(&only.prompt) => {
                    password_used = true;
                    vec![
                        self.credentials
                            .password(retry)
                            .await
                            .ok_or(ConnectError::Cancelled)?,
                    ]
                }
                _ => {
                    let prompts = prompts
                        .into_iter()
                        .map(|p| ChallengePrompt {
                            text: p.prompt,
                            visible: p.echo,
                        })
                        .collect();
                    self.credentials
                        .answers(title, instructions, prompts)
                        .await
                        .ok_or(ConnectError::Cancelled)?
                }
            };
            let answers = answers.iter().map(|a| a.expose().to_owned()).collect();
            let respond = self
                .handle
                .authenticate_keyboard_interactive_respond(answers);
            response = reply(respond).await?;
        }
    }
}

/// Reconhece o pedido da senha da conta, sem confundir com senhas de uso único.
fn asks_password(prompt: &str) -> bool {
    let prompt = prompt.to_lowercase();
    let one_time = [
        "one-time", "one time", "otp", "token", "code", "código", "única",
    ];
    ["password", "senha"].iter().any(|w| prompt.contains(w))
        && !one_time.iter().any(|w| prompt.contains(w))
}

#[async_trait]
impl SshConnector for RusshConnector {
    async fn connect(
        &self,
        target: &Target,
        login: &Login,
        known_algorithms: &[String],
        gate: IdentityGate,
        credentials: &dyn Credentials,
    ) -> Result<Box<dyn SshConnection>, ConnectError> {
        let endpoint = target.endpoint();
        let software = Arc::new(OnceLock::new());
        let dismissed = Arc::new(AtomicBool::new(false));
        let published = Published::default();
        let connecting = client::connect(
            Arc::new(config(known_algorithms)),
            (endpoint.address(), endpoint.port()),
            Client {
                gate,
                software: Arc::clone(&software),
                dismissed: Arc::clone(&dismissed),
                published: Arc::clone(&published),
            },
        );
        let mut handle = tokio::time::timeout(CONNECT_TIMEOUT, connecting)
            .await
            .map_err(|_| ConnectError::TimedOut)?
            .map_err(failed)?;
        let mut authentication = Authentication {
            handle: &mut handle,
            user: target.user(),
            credentials,
            requests: 0,
        };
        authentication.run(login).await?;
        let account = (target.user().to_owned(), endpoint.clone());
        let mut leftovers = self
            .leftovers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let leftovers = leftovers.entry(account).or_default().clone();
        Ok(Box::new(RusshConnection {
            handle,
            software,
            dismissed,
            published,
            leftovers,
        }))
    }
}

/// Espera o servidor aceitar ou recusar o que se pediu no canal.
async fn accepted(channel: &mut Channel<client::Msg>) -> Result<bool, russh::Error> {
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Success) => return Ok(true),
            Some(ChannelMsg::Failure) => return Ok(false),
            Some(_) => {}
            None => return Err(russh::Error::Disconnect),
        }
    }
}

struct RusshConnection {
    handle: Handle<Client>,
    software: Arc<OnceLock<String>>,
    dismissed: Arc<AtomicBool>,
    published: Published,
    leftovers: Leftovers,
}

/// O que chega por uma porta do servidor.
struct Arriving(mpsc::Receiver<Box<dyn Stream>>);

#[async_trait]
impl PortListener for Arriving {
    async fn accept(&mut self) -> Box<dyn Stream> {
        match self.0.recv().await {
            Some(stream) => stream,
            // A conexão acabou. Quem cuida dela percebe por outro caminho.
            None => std::future::pending().await,
        }
    }
}

impl RusshConnection {
    fn published(&self) -> MutexGuard<'_, Publication> {
        self.published
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl SshConnection for RusshConnection {
    async fn open_shell(&self, size: TerminalSize) -> Result<Shell, ConnectError> {
        let mut channel = reply(self.handle.channel_open_session()).await?;
        channel
            .request_pty(
                true,
                "xterm-256color",
                size.cols().into(),
                size.rows().into(),
                0,
                0,
                &[],
            )
            .await
            .map_err(failed)?;
        let refused = !reply(accepted(&mut channel)).await?;
        // Alguns servidores recusam variáveis; por isso não se espera resposta.
        channel
            .set_env(false, "COLORTERM", "truecolor")
            .await
            .map_err(failed)?;
        channel.request_shell(false).await.map_err(failed)?;
        let (output, input) = channel.split();
        Ok(Shell {
            input: Box::new(Input(input)),
            output: Box::new(Output(output)),
            refused,
        })
    }

    async fn run(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ConnectError> {
        let mut channel = reply(self.handle.channel_open_session()).await?;
        channel.exec(true, command).await.map_err(failed)?;
        if !input.is_empty() {
            channel.data_bytes(input.to_vec()).await.map_err(failed)?;
        }
        channel.eof().await.map_err(failed)?;
        let (mut status, mut stdout) = (None, Vec::new());
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } => {
                    let room = MAX_OUTPUT.saturating_sub(stdout.len());
                    stdout.extend_from_slice(&data[..data.len().min(room)]);
                }
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                ChannelMsg::Failure => {
                    return Err(ConnectError::Protocol(
                        "o servidor recusou o comando".into(),
                    ));
                }
                _ => {}
            }
        }
        Ok(CommandOutput { status, stdout })
    }

    async fn open_files(&self) -> Result<Arc<dyn FileSystem>, ConnectError> {
        let mut channel = reply(self.handle.channel_open_session()).await?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(failed)?;
        if !reply(accepted(&mut channel)).await? {
            return Err(ConnectError::NoFileAccess);
        }
        // Uma chave limitada a um comando interativo o executa aqui, e ele nunca responde.
        let files = Sftp::new(channel.into_stream(), self.leftovers.clone());
        match tokio::time::timeout(FILES_TIMEOUT, files).await {
            Ok(Ok(files)) => Ok(Arc::new(files)),
            _ => Err(ConnectError::NoFileAccess),
        }
    }

    async fn open_direct(&self, to: &Destination) -> Result<Box<dyn Stream>, ForwardError> {
        // A origem é só informativa.
        let opening =
            self.handle
                .channel_open_direct_tcpip(to.address(), to.port().into(), "127.0.0.1", 0);
        match opening.await {
            Ok(channel) => Ok(Box::new(channel.into_stream())),
            Err(russh::Error::ChannelOpenFailure(
                ChannelOpenFailure::AdministrativelyProhibited,
            )) => Err(ForwardError::Prohibited),
            Err(russh::Error::ChannelOpenFailure(_)) => Err(ForwardError::Unreachable),
            Err(_) => Err(ForwardError::Closed),
        }
    }

    async fn listen(&self, port: u16) -> Result<Box<dyn PortListener>, ListenError> {
        // Antes do pedido: a primeira ligação pode chegar junto com a resposta.
        let (sender, arriving) = mpsc::channel(MAX_WAITING);
        *self.published() = Some((port, sender));
        let asking = self.handle.tcpip_forward(SERVER_ONLY, port.into());
        let error = match tokio::time::timeout(REPLY_TIMEOUT, asking).await {
            Ok(Ok(_)) => return Ok(Box::new(Arriving(arriving))),
            Ok(Err(russh::Error::RequestDenied)) => ListenError::Refused,
            _ => ListenError::Closed,
        };
        *self.published() = None;
        Err(error)
    }

    async fn mark_tunnel(&self) -> bool {
        let Some(mark) = Mark::of(self.software()) else {
            return false;
        };
        let Ok(mut channel) = reply(self.handle.channel_open_session()).await else {
            return false;
        };
        if channel.exec(true, mark.command.as_str()).await.is_err() {
            return false;
        }
        // Antes da resposta, quem terminou foi outra coisa, como o comando único de uma chave.
        let (mut answer, mut ready) = (Vec::new(), false);
        while let Some(message) = channel.wait().await {
            let end = match message {
                ChannelMsg::Data { data } if !ready => {
                    let room = MAX_OUTPUT.saturating_sub(answer.len());
                    answer.extend_from_slice(&data[..data.len().min(room)]);
                    ready = String::from_utf8_lossy(&answer).contains(tunnel_mark::READY);
                    continue;
                }
                ChannelMsg::ExitStatus { exit_status } => End::Code(exit_status),
                ChannelMsg::ExitSignal {
                    signal_name: Sig::USR1,
                    ..
                } => End::User1,
                ChannelMsg::Failure | ChannelMsg::ExitSignal { .. } => return false,
                _ => continue,
            };
            return ready && mark.was_dismissed(&end);
        }
        false
    }

    fn software(&self) -> &str {
        self.software.get().map_or("", String::as_str)
    }

    fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    fn closed_by_server(&self) -> bool {
        self.dismissed.load(Ordering::Relaxed)
    }

    async fn disconnect(&self) {
        let published = self.published().take();
        if let Some((port, _)) = published {
            // Para a porta já estar livre se o túnel for ligado de novo em seguida.
            let releasing = self.handle.cancel_tcpip_forward(SERVER_ONLY, port.into());
            let _ = tokio::time::timeout(RELEASE_TIMEOUT, releasing).await;
        }
        // Se a conexão já caiu, não há o que encerrar.
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "")
            .await;
    }
}

struct Input(ChannelWriteHalf<client::Msg>);

#[async_trait]
impl ShellInput for Input {
    async fn write(&self, data: Vec<u8>) -> Result<(), SessionClosed> {
        self.0.data_bytes(data).await.map_err(|_| SessionClosed)
    }

    async fn resize(&self, size: TerminalSize) -> Result<(), SessionClosed> {
        self.0
            .window_change(size.cols().into(), size.rows().into(), 0, 0)
            .await
            .map_err(|_| SessionClosed)
    }
}

struct Output(ChannelReadHalf);

#[async_trait]
impl ShellOutput for Output {
    async fn next(&mut self) -> Option<ShellEvent> {
        loop {
            match self.0.wait().await? {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    return Some(ShellEvent::Data(data.to_vec()));
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    return Some(ShellEvent::Exit(exit_status));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use russh::keys::Algorithm;
    use russh::keys::key::safe_rng;
    use russh::server::{self, ChannelOpenHandle};
    use sshm_domain::secret::Secret;

    use super::*;

    #[test]
    fn prefers_post_quantum_key_exchange_with_classic_fallback() {
        let offered = config(&[]).preferred.kex;
        let kex: Vec<&str> = offered.iter().map(|k| k.as_ref()).collect();
        assert!(kex[0].starts_with("mlkem768"), "{kex:?}");
        assert!(kex.contains(&"curve25519-sha256"), "{kex:?}");
    }

    #[test]
    fn recorded_key_type_is_negotiated_first() {
        let keys = config(&["ssh-rsa".into()]).preferred.key;
        assert!(keys[0].as_str().starts_with("rsa-sha2-"), "{keys:?}");
    }

    #[test]
    fn one_time_codes_are_not_confused_with_the_password() {
        assert!(asks_password("(teste@servidor) Password: "));
        assert!(asks_password("Senha: "));
        assert!(!asks_password("One-time password (OATH): "));
        assert!(!asks_password("Verification code: "));
    }

    /// Aceita a senha e nunca responde ao pedido de canal, mas continua dando sinais de vida.
    #[derive(Default)]
    struct Silent(Vec<ChannelOpenHandle>);

    impl server::Handler for Silent {
        type Error = russh::Error;

        async fn auth_password(&mut self, _: &str, _: &str) -> Result<server::Auth, russh::Error> {
            Ok(server::Auth::Accept)
        }
        async fn channel_open_session(
            &mut self,
            _: Channel<server::Msg>,
            reply: ChannelOpenHandle,
            _: &mut server::Session,
        ) -> Result<(), russh::Error> {
            self.0.push(reply);
            Ok(())
        }
    }

    struct Typed;

    #[async_trait]
    impl Credentials for Typed {
        async fn password(&self, _: bool) -> Option<Secret> {
            Some(Secret::new("x"))
        }
        async fn passphrase(&self, _: bool) -> Option<Secret> {
            None
        }
        async fn answers(
            &self,
            _: String,
            _: String,
            _: Vec<ChallengePrompt>,
        ) -> Option<Vec<Secret>> {
            None
        }
    }

    #[tokio::test]
    async fn a_terminal_that_never_opens_is_given_up() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let key = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap();
        tokio::spawn(async move {
            let mut config = server::Config::default();
            config.keys = vec![key];
            let (stream, _) = listener.accept().await.unwrap();
            let running = server::run_stream(Arc::new(config), stream, Silent::default()).await;
            let _ = running.unwrap().await;
        });
        let target = Target::new("127.0.0.1", port, "ana").unwrap();
        let connector = RusshConnector::default();
        let gate: IdentityGate = Arc::new(|_| true);
        let connection = connector
            .connect(&target, &Login::Password, &[], gate, &Typed)
            .await
            .unwrap();
        // Daqui em diante o relógio pula as esperas. Dez minutos já seriam para sempre.
        tokio::time::pause();
        let size = TerminalSize::new(80, 24);
        let opening = connection.open_shell(size);
        let opened = tokio::time::timeout(Duration::from_secs(600), opening).await;
        assert!(matches!(
            opened.expect("esperou para sempre"),
            Err(ConnectError::TimedOut)
        ));
        assert!(!connection.is_closed());
    }
}
