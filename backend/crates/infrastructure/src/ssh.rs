use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use russh::client::{self, Handle};
use russh::keys::{
    Error as KeyError, PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key,
};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect, Preferred};
use sshm_application::ports::{
    ConnectError, Credential, IdentityGate, SessionClosed, Shell, ShellEvent, ShellInput,
    ShellOutput, SshConnection, SshConnector,
};
use sshm_domain::target::Target;
use sshm_domain::terminal::TerminalSize;

use crate::known_hosts::describe;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const AUTH_TIMEOUT: Duration = Duration::from_secs(30);

/// Conexões SSH feitas com a biblioteca russh.
#[derive(Default)]
pub struct RusshConnector;

struct Client {
    gate: IdentityGate,
}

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

fn failed(error: russh::Error) -> ConnectError {
    match error {
        russh::Error::UnknownKey => ConnectError::IdentityRejected,
        russh::Error::IO(e) => ConnectError::Unreachable(e.to_string()),
        russh::Error::ConnectionTimeout | russh::Error::KeepaliveTimeout => ConnectError::TimedOut,
        e => ConnectError::Protocol(e.to_string()),
    }
}

async fn authenticate(
    handle: &mut Handle<Client>,
    user: &str,
    credential: &Credential,
) -> Result<bool, ConnectError> {
    let result = match credential {
        Credential::Password(password) => {
            handle.authenticate_password(user, password.expose()).await
        }
        Credential::KeyFile { path, passphrase } => {
            let (path, passphrase) = (path.clone(), passphrase.clone());
            // Abrir uma chave protegida é lento de propósito; não pode travar as outras sessões.
            let key = tokio::task::spawn_blocking(move || {
                load_secret_key(&path, passphrase.as_ref().map(|p| p.expose()))
            })
            .await
            .map_err(|e| ConnectError::KeyUnreadable(e.to_string()))?
            .map_err(|e| match e {
                KeyError::KeyIsEncrypted
                | KeyError::SshKey(russh::keys::ssh_key::Error::Crypto) => {
                    ConnectError::PassphraseRequired
                }
                e => ConnectError::KeyUnreadable(e.to_string()),
            })?;
            let hash = if key.algorithm().is_rsa() {
                handle
                    .best_supported_rsa_hash()
                    .await
                    .map_err(failed)?
                    .flatten()
            } else {
                None
            };
            handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await
        }
    };
    Ok(result.map_err(failed)?.success())
}

#[async_trait]
impl SshConnector for RusshConnector {
    async fn connect(
        &self,
        target: &Target,
        credential: &Credential,
        known_algorithms: &[String],
        gate: IdentityGate,
    ) -> Result<Box<dyn SshConnection>, ConnectError> {
        let endpoint = target.endpoint();
        let connecting = client::connect(
            Arc::new(config(known_algorithms)),
            (endpoint.address(), endpoint.port()),
            Client { gate },
        );
        let mut handle = tokio::time::timeout(CONNECT_TIMEOUT, connecting)
            .await
            .map_err(|_| ConnectError::TimedOut)?
            .map_err(failed)?;
        let accepted = tokio::time::timeout(
            AUTH_TIMEOUT,
            authenticate(&mut handle, target.user(), credential),
        )
        .await
        .map_err(|_| ConnectError::TimedOut)??;
        if !accepted {
            return Err(ConnectError::AuthenticationFailed);
        }
        Ok(Box::new(RusshConnection { handle }))
    }
}

struct RusshConnection {
    handle: Handle<Client>,
}

#[async_trait]
impl SshConnection for RusshConnection {
    async fn open_shell(&self, size: TerminalSize) -> Result<Shell, ConnectError> {
        let channel = self.handle.channel_open_session().await.map_err(failed)?;
        channel
            .request_pty(
                false,
                "xterm-256color",
                size.cols().into(),
                size.rows().into(),
                0,
                0,
                &[],
            )
            .await
            .map_err(failed)?;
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
        })
    }

    async fn disconnect(&self) {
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
