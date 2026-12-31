use serde::{Deserialize, Serialize};
use sshm_application::tunnels::{Reach, TunnelState, TunnelStatus, Tunnels};
use sshm_domain::tunnel::{Tunnel, TunnelDraft, Way};
use tauri::State;

use super::{CommandError, CommandResult};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelDetailsDto {
    name: String,
    local_port: u16,
    host: String,
    #[serde(flatten)]
    way: WayDto,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "way", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum WayDto {
    Local { destination: String },
    Reverse { server_port: u16 },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatusDto {
    id: String,
    state: &'static str,
    since: Option<u64>,
    error: Option<String>,
    reach: Option<&'static str>,
    links: usize,
}

#[derive(Serialize)]
pub struct TunnelDto {
    id: String,
    details: TunnelDetailsDto,
    acknowledged: bool,
    status: TunnelStatusDto,
}

impl TryFrom<TunnelDetailsDto> for TunnelDraft {
    type Error = CommandError;

    fn try_from(d: TunnelDetailsDto) -> CommandResult<Self> {
        Ok(Self {
            name: d.name,
            local_port: d.local_port,
            host: d.host,
            way: match d.way {
                WayDto::Local { destination } => Way::Local {
                    destination: destination.parse()?,
                },
                WayDto::Reverse { server_port } => Way::Reverse { server_port },
            },
        })
    }
}

impl From<TunnelStatus> for TunnelStatusDto {
    fn from(status: TunnelStatus) -> Self {
        Self {
            id: status.id,
            state: match status.state {
                TunnelState::Stopped => "stopped",
                TunnelState::Starting => "starting",
                TunnelState::Open => "open",
                TunnelState::Reconnecting => "reconnecting",
            },
            since: status.since,
            error: status.error,
            reach: status.reach.map(|reach| match reach {
                Reach::ServerOnly => "server",
                Reach::Network => "network",
                Reach::Unknown => "unknown",
            }),
            links: status.links,
        }
    }
}

impl From<(Tunnel, TunnelStatus)> for TunnelDto {
    fn from((tunnel, status): (Tunnel, TunnelStatus)) -> Self {
        Self {
            id: tunnel.id,
            details: TunnelDetailsDto {
                name: tunnel.details.name,
                local_port: tunnel.details.local_port,
                host: tunnel.details.host,
                way: match tunnel.details.way {
                    Way::Local { destination } => WayDto::Local {
                        destination: destination.to_string(),
                    },
                    Way::Reverse { server_port } => WayDto::Reverse { server_port },
                },
            },
            acknowledged: tunnel.acknowledged,
            status: status.into(),
        }
    }
}

#[tauri::command(async)]
pub fn tunnel_list(tunnels: State<'_, Tunnels>) -> CommandResult<Vec<TunnelDto>> {
    Ok(tunnels.list()?.into_iter().map(Into::into).collect())
}

/// Devolve o identificador do túnel criado.
#[tauri::command(async)]
pub fn tunnel_create(
    tunnels: State<'_, Tunnels>,
    details: TunnelDetailsDto,
) -> CommandResult<String> {
    Ok(tunnels.create(details.try_into()?)?.id)
}

#[tauri::command]
pub async fn tunnel_update(
    tunnels: State<'_, Tunnels>,
    id: String,
    details: TunnelDetailsDto,
) -> CommandResult<()> {
    Ok(tunnels.update(&id, details.try_into()?).await?)
}

#[tauri::command]
pub async fn tunnel_remove(tunnels: State<'_, Tunnels>, id: String) -> CommandResult<()> {
    Ok(tunnels.remove(&id).await?)
}

#[tauri::command(async)]
pub fn tunnel_restore(tunnels: State<'_, Tunnels>, id: String) -> CommandResult<()> {
    Ok(tunnels.restore(&id)?)
}

#[tauri::command]
pub async fn tunnel_start(
    tunnels: State<'_, Tunnels>,
    id: String,
    allow_network: bool,
) -> CommandResult<()> {
    Ok(tunnels.start(&id, allow_network).await?)
}

/// O usuário leu o que o túnel reverso deixa acessível.
#[tauri::command(async)]
pub fn tunnel_acknowledge(tunnels: State<'_, Tunnels>, id: String) -> CommandResult<()> {
    Ok(tunnels.acknowledge(&id)?)
}

#[tauri::command]
pub async fn tunnel_stop(tunnels: State<'_, Tunnels>, id: String) -> CommandResult<()> {
    tunnels.stop(&id).await;
    Ok(())
}
