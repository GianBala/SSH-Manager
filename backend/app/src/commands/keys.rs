use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sshm_application::keys::Keys;
use sshm_domain::key::{KeyInfo, KeyKind, KeyName};
use tauri::State;

use super::{CommandResult, existing_key, optional_secret};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyDto {
    name: String,
    kind: String,
    encrypted: bool,
    fingerprint: Option<String>,
    public_line: Option<String>,
    created: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KindDto {
    Ed25519,
    Rsa,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledDto {
    added: bool,
    in_use: bool,
}

impl From<KeyInfo> for KeyDto {
    fn from(key: KeyInfo) -> Self {
        let (fingerprint, public_line) = key.public.map(|p| (p.fingerprint, p.line)).unzip();
        Self {
            name: key.name.as_str().to_owned(),
            kind: key.kind,
            encrypted: key.encrypted,
            fingerprint,
            public_line,
            created: key.created,
        }
    }
}

#[tauri::command]
pub async fn key_list(keys: State<'_, Keys>) -> CommandResult<Vec<KeyDto>> {
    Ok(keys.list().await?.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn key_generate(
    keys: State<'_, Keys>,
    name: String,
    kind: KindDto,
    passphrase: Option<String>,
) -> CommandResult<KeyDto> {
    let kind = match kind {
        KindDto::Ed25519 => KeyKind::Ed25519,
        KindDto::Rsa => KeyKind::Rsa,
    };
    let key = keys.generate(KeyName::new(&name)?, kind, optional_secret(passphrase));
    Ok(key.await?.into())
}

#[tauri::command]
pub async fn key_import(
    keys: State<'_, Keys>,
    path: PathBuf,
    name: String,
    passphrase: Option<String>,
) -> CommandResult<KeyDto> {
    let key = keys.import(path, KeyName::new(&name)?, optional_secret(passphrase));
    Ok(key.await?.into())
}

/// Entradas do `~/.ssh/config` que deixam de funcionar se a chave mudar de nome ou sair.
#[tauri::command]
pub async fn key_cited_by(keys: State<'_, Keys>, name: String) -> CommandResult<Vec<String>> {
    Ok(keys.cited_by(existing_key(&name)?).await?)
}

#[tauri::command]
pub async fn key_rename(keys: State<'_, Keys>, old: String, new: String) -> CommandResult<()> {
    Ok(keys
        .rename(existing_key(&old)?, KeyName::new(&new)?)
        .await?)
}

#[tauri::command]
pub async fn key_delete(keys: State<'_, Keys>, name: String) -> CommandResult<()> {
    Ok(keys.delete(existing_key(&name)?).await?)
}

#[tauri::command]
pub async fn key_install(
    keys: State<'_, Keys>,
    name: String,
    host: String,
) -> CommandResult<InstalledDto> {
    let installed = keys.install(existing_key(&name)?, &host).await?;
    Ok(InstalledDto {
        added: installed.added,
        in_use: installed.in_use,
    })
}
