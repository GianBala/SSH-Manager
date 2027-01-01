use serde::{Deserialize, Serialize};
use sshm_application::hosts::{Hosts, ImportCandidate};
use sshm_domain::host::{Host, HostAuth, HostDraft};
use sshm_domain::os::Os;
use tauri::State;

use super::{CommandError, CommandResult, existing_key, optional_secret};

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AuthDto {
    Password,
    Key { name: String },
}

#[derive(Serialize, Deserialize)]
pub struct DetailsDto {
    name: String,
    group: String,
    address: String,
    port: u16,
    user: String,
    auth: AuthDto,
    snippet: Option<String>,
    folder: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostDto {
    id: String,
    details: DetailsDto,
    os: Option<&'static str>,
    last_connected: Option<i64>,
    favorites: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateDto {
    alias: String,
    details: DetailsDto,
    already_saved: bool,
    key_not_found: bool,
    needs_proxy: bool,
}

impl From<HostDraft> for DetailsDto {
    fn from(d: HostDraft) -> Self {
        Self {
            snippet: d.snippet,
            folder: d.folder,
            name: d.name,
            group: d.group,
            address: d.address,
            port: d.port,
            user: d.user,
            auth: match d.auth {
                HostAuth::Password => AuthDto::Password,
                HostAuth::Key(name) => AuthDto::Key {
                    name: name.as_str().to_owned(),
                },
            },
        }
    }
}

impl TryFrom<DetailsDto> for HostDraft {
    type Error = CommandError;

    fn try_from(d: DetailsDto) -> CommandResult<Self> {
        Ok(Self {
            snippet: d.snippet,
            folder: d.folder,
            name: d.name,
            group: d.group,
            address: d.address,
            port: d.port,
            user: d.user,
            auth: match d.auth {
                AuthDto::Password => HostAuth::Password,
                AuthDto::Key { name } => HostAuth::Key(existing_key(&name)?),
            },
        })
    }
}

impl From<Host> for HostDto {
    fn from(host: Host) -> Self {
        Self {
            id: host.id,
            details: host.details.into(),
            os: host.os.map(Os::name),
            last_connected: host.last_connected,
            favorites: host.favorites,
        }
    }
}

impl From<ImportCandidate> for CandidateDto {
    fn from(c: ImportCandidate) -> Self {
        Self {
            alias: c.alias,
            details: c.details.into(),
            already_saved: c.already_saved,
            key_not_found: c.key_not_found,
            needs_proxy: c.needs_proxy,
        }
    }
}

#[tauri::command(async)]
pub fn host_list(hosts: State<'_, Hosts>) -> CommandResult<Vec<HostDto>> {
    Ok(hosts.list()?.into_iter().map(Into::into).collect())
}

#[tauri::command(async)]
pub fn host_create(hosts: State<'_, Hosts>, details: DetailsDto) -> CommandResult<HostDto> {
    Ok(hosts.create(details.try_into()?)?.into())
}

#[tauri::command(async)]
pub fn host_update(hosts: State<'_, Hosts>, id: String, details: DetailsDto) -> CommandResult<()> {
    Ok(hosts.update(&id, details.try_into()?)?)
}

#[tauri::command(async)]
pub fn host_set_favorite(
    hosts: State<'_, Hosts>,
    id: String,
    folder: String,
    favorite: bool,
) -> CommandResult<()> {
    Ok(hosts.set_favorite(&id, &folder, favorite)?)
}

#[tauri::command]
pub async fn host_remove(hosts: State<'_, Hosts>, id: String) -> CommandResult<bool> {
    Ok(hosts.remove(&id).await?)
}

#[tauri::command]
pub async fn host_restore(hosts: State<'_, Hosts>, id: String) -> CommandResult<()> {
    Ok(hosts.restore(&id).await?)
}

/// A tela só fica sabendo se há uma senha guardada, nunca qual é. `null`: cofre bloqueado.
#[tauri::command]
pub async fn host_has_password(hosts: State<'_, Hosts>, id: String) -> CommandResult<Option<bool>> {
    Ok(hosts.has_password(&id).await?)
}

/// O destino da senha guardada, se for outro. Ela não é usada no atual até o usuário permitir.
#[tauri::command(async)]
pub fn host_password_elsewhere(
    hosts: State<'_, Hosts>,
    id: String,
) -> CommandResult<Option<String>> {
    Ok(hosts.password_elsewhere(&id)?)
}

#[tauri::command(async)]
pub fn host_keep_password(hosts: State<'_, Hosts>, id: String) -> CommandResult<()> {
    Ok(hosts.keep_password(&id)?)
}

#[tauri::command]
pub async fn host_set_password(
    hosts: State<'_, Hosts>,
    id: String,
    password: Option<String>,
) -> CommandResult<()> {
    Ok(hosts.set_password(&id, optional_secret(password)).await?)
}

#[tauri::command]
pub async fn import_preview(
    hosts: State<'_, Hosts>,
    group: String,
) -> CommandResult<Vec<CandidateDto>> {
    let found = hosts.preview_import(&group).await?;
    Ok(found.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn import_hosts(
    hosts: State<'_, Hosts>,
    aliases: Vec<String>,
    group: String,
) -> CommandResult<usize> {
    Ok(hosts.import(&aliases, &group).await?)
}
