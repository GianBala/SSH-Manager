use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sshm_domain::host::{HostAuth, HostId};
use sshm_domain::key::{KeyInfo, KeyKind, KeyName};
use sshm_domain::os::Os;
use sshm_domain::secret::Secret;
use sshm_domain::ssh_config;
use thiserror::Error;

use crate::blocking;
use crate::connections::{Connections, OpenError, passphrase_id};
use crate::ports::{
    CommandOutput, ConnectError, HostRepository, KeyStore, KeyStoreError, SshConfigSource,
    SshConnection, StoreError,
};
use crate::secrets::Secrets;

const INSTALL_TIMEOUT: Duration = Duration::from_secs(20);

/// Acrescenta ao `authorized_keys` a linha recebida pela entrada padrão.
///
/// - Só acrescenta (`>>`): nada do que já existe é reescrito.
/// - Compara o segundo campo, o material da chave, e ignora linhas comentadas.
/// - Garante a quebra de linha antes, para não emendar na última chave do arquivo.
/// - Sem aspas simples, `!` ou quebras de linha, para passar intacto por bash, fish ou csh.
const INSTALL_SCRIPT: &str = r#"umask 077; IFS= read -r line || exit 3; set -- $line; key=$2; test -n "$key" || exit 3; dir="$HOME/.ssh"; file="$dir/authorized_keys"; mkdir -p "$dir" || exit 4; if test -f "$file" && grep -v "^[[:space:]]*#" "$file" | grep -qF -e "$key"; then echo present; exit 0; fi; if test -s "$file" && test -n "$(tail -c 1 "$file")"; then echo >> "$file" || exit 5; fi; printf "%s\n" "$line" >> "$file" || exit 5; echo added"#;

#[derive(Debug, Error)]
pub enum KeysError {
    #[error(transparent)]
    Key(#[from] KeyStoreError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, Error)]
pub enum InstallError {
    #[error(transparent)]
    Open(#[from] OpenError),
    #[error("a parte pública desta chave não está disponível")]
    NoPublicKey,
    #[error(
        "a instalação automática não é oferecida em servidores Windows; acrescente a chave pública ao authorized_keys dele"
    )]
    WindowsServer,
    #[error("o servidor não permitiu alterar o authorized_keys (código {})", .0.map_or("ausente".to_owned(), |c| c.to_string()))]
    Refused(Option<u32>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Installed {
    /// `false` se a chave já estava no servidor.
    pub added: bool,
    /// O servidor aceitou entrar com a chave, e o host passou a usá-la.
    pub in_use: bool,
}

pub struct Keys {
    store: Arc<dyn KeyStore>,
    config: Arc<dyn SshConfigSource>,
    hosts: Arc<dyn HostRepository>,
    connections: Arc<Connections>,
    secrets: Secrets,
}

impl Keys {
    pub fn new(
        store: Arc<dyn KeyStore>,
        config: Arc<dyn SshConfigSource>,
        hosts: Arc<dyn HostRepository>,
        connections: Arc<Connections>,
        secrets: Secrets,
    ) -> Self {
        Self {
            store,
            config,
            hosts,
            connections,
            secrets,
        }
    }

    async fn with_store<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn KeyStore) -> Result<T, KeyStoreError> + Send + 'static,
    ) -> Result<T, KeysError> {
        let store = Arc::clone(&self.store);
        Ok(blocking(move || work(store.as_ref())).await?)
    }

    pub async fn list(&self) -> Result<Vec<KeyInfo>, KeysError> {
        self.with_store(|s| s.list()).await
    }

    pub async fn generate(
        &self,
        name: KeyName,
        kind: KeyKind,
        passphrase: Option<Secret>,
    ) -> Result<KeyInfo, KeysError> {
        self.with_store(move |s| s.generate(&name, kind, passphrase.as_ref()))
            .await
    }

    pub async fn import(
        &self,
        source: PathBuf,
        name: KeyName,
        passphrase: Option<Secret>,
    ) -> Result<KeyInfo, KeysError> {
        self.with_store(move |s| s.import(&source, &name, passphrase.as_ref()))
            .await
    }

    /// Entradas do `~/.ssh/config` que citam a chave. O arquivo é do usuário, e o aplicativo não o
    /// altera: elas deixam de funcionar se a chave mudar de nome ou for excluída.
    pub async fn cited_by(&self, name: KeyName) -> Result<Vec<String>, KeysError> {
        let (store, config) = (Arc::clone(&self.store), Arc::clone(&self.config));
        Ok(blocking(move || {
            let is_key = |file: &str| store.find(file).as_ref() == Some(&name);
            Ok::<_, StoreError>(ssh_config::citing(&config.read()?, is_key))
        })
        .await?)
    }

    /// Renomeia os arquivos e atualiza os hosts que usam a chave.
    pub async fn rename(&self, old: KeyName, new: KeyName) -> Result<(), KeysError> {
        if old == new {
            return Ok(());
        }
        let (from, to) = (old.clone(), new.clone());
        self.with_store(move |s| s.rename(&from, &to)).await?;
        if let Err(error) = self.hosts.change_key(&old, Some(&new)) {
            // Sem isto os hosts apontariam para um arquivo que não existe mais.
            self.with_store(move |s| s.rename(&new, &old)).await?;
            return Err(error.into());
        }
        Ok(())
    }

    /// Apaga os dois arquivos, e os hosts que usavam a chave voltam a pedir senha.
    pub async fn delete(&self, name: KeyName) -> Result<(), KeysError> {
        let removed = name.clone();
        let info = self
            .with_store(move |s| {
                let info = s.get(&removed)?;
                s.delete(&removed)?;
                Ok(info)
            })
            .await?;
        self.hosts.change_key(&name, None)?;
        if info.encrypted {
            let fingerprint = info.public.as_ref().map(|p| p.fingerprint.as_str());
            // A passphrase sem a chave não serve para nada; se o cofre falhar, não há prejuízo.
            let _ = self.secrets.delete(passphrase_id(&name, fingerprint)).await;
        }
        Ok(())
    }

    /// Instala a parte pública no servidor, entrando do jeito já cadastrado no host.
    pub async fn install(&self, name: KeyName, host: &HostId) -> Result<Installed, InstallError> {
        let store = Arc::clone(&self.store);
        let wanted = name.clone();
        let info = blocking(move || store.get(&wanted))
            .await
            .map_err(OpenError::from)?;
        let public = info.public.ok_or(InstallError::NoPublicKey)?;

        let (host, connection) = self.connections.connect(host).await?;
        if Os::from_software(connection.software()) == Some(Os::Windows) {
            connection.disconnect().await;
            return Err(InstallError::WindowsServer);
        }
        let result = append_key(connection.as_ref(), &public.line).await;
        connection.disconnect().await;
        let added = result?;

        // O host só passa a usar a chave depois de um teste, para não perder o acesso.
        let auth = HostAuth::Key(name.clone());
        if host.details.auth == auth {
            return Ok(Installed {
                added,
                in_use: true,
            });
        }
        let Ok(test) = self.connections.connect_with(&host, &auth).await else {
            return Ok(Installed {
                added,
                in_use: false,
            });
        };
        test.disconnect().await;
        // O cadastro pode ter mudado durante a espera, e o teste só vale para o destino testado.
        let now = self.hosts.get(&host.id).map_err(OpenError::from)?;
        let in_use = now.is_some_and(|now| now.details.login() == host.details.login());
        if in_use {
            self.hosts
                .set_key(&host.id, &name)
                .map_err(OpenError::from)?;
        }
        Ok(Installed { added, in_use })
    }
}

async fn append_key(connection: &dyn SshConnection, line: &str) -> Result<bool, InstallError> {
    let command = format!("sh -c '{INSTALL_SCRIPT}'");
    let input = format!("{line}\n");
    let running = connection.run(&command, input.as_bytes());
    let CommandOutput { status, stdout } = tokio::time::timeout(INSTALL_TIMEOUT, running)
        .await
        .map_err(|_| OpenError::from(ConnectError::TimedOut))?
        .map_err(OpenError::from)?;
    // Mensagens de boas-vindas podem vir antes da resposta.
    let answer = String::from_utf8_lossy(&stdout);
    match (status, answer.lines().last().map(str::trim)) {
        (Some(0), Some("added")) => Ok(true),
        (Some(0), Some("present")) => Ok(false),
        (status, _) => Err(InstallError::Refused(status)),
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
