//! Quem está conectado ao servidor SSH deste computador.

use std::net::SocketAddr;
use std::sync::{Mutex, PoisonError};

use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
use sshm_application::ports::{Incoming, ProcessId, ServerError};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::system;

/// Uma conexão aberta com o servidor, e os processos donos dela. No Linux, eles só aparecem para um
/// administrador; no Windows, o dono é sempre o processo principal, e não o que atende a pessoa.
pub(super) struct Socket {
    pub remote: SocketAddr,
    #[cfg_attr(windows, allow(dead_code, reason = "lá, o dono não diz quem atende"))]
    pub pids: Vec<u32>,
}

fn sockets(wanted: TcpState, ports: &[u16]) -> Result<Vec<Socket>, ServerError> {
    let families = AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6;
    let all = get_sockets_info(families, ProtocolFlags::TCP)
        .map_err(|e| ServerError::Unavailable(e.to_string()))?;
    let found = all
        .into_iter()
        .filter_map(|socket| match socket.protocol_socket_info {
            ProtocolSocketInfo::Tcp(tcp)
                if tcp.state == wanted && ports.contains(&tcp.local_port) =>
            {
                Some(Socket {
                    remote: SocketAddr::new(tcp.remote_addr.to_canonical(), tcp.remote_port),
                    pids: socket.associated_pids,
                })
            }
            _ => None,
        });
    Ok(found.collect())
}

/// Diz se algum programa atende em uma das portas.
pub fn is_listening(ports: &[u16]) -> bool {
    sockets(TcpState::Listen, ports).is_ok_and(|found| !found.is_empty())
}

/// Nenhum processo é lido a mais do que o necessário.
pub(super) fn processes(which: ProcessesToUpdate<'_>) -> System {
    let mut system = System::new();
    let details = ProcessRefreshKind::nothing()
        .without_tasks()
        .with_user(UpdateKind::Always);
    system.refresh_processes_specifics(which, true, details);
    system
}

pub(super) fn is_server(process: &Process) -> bool {
    let name = process.name().to_string_lossy().to_lowercase();
    name.starts_with("sshd")
}

#[derive(Default)]
pub struct Connections {
    /// O que já se sabe das conexões abertas, para não procurar de novo a cada leitura.
    known: Mutex<system::Known>,
}

impl Connections {
    pub fn list(&self, ports: &[u16]) -> Result<Vec<Incoming>, ServerError> {
        let open = sockets(TcpState::Established, ports)?;
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if open.is_empty() {
            *known = system::Known::default();
            return Ok(Vec::new());
        }
        Ok(system::connections(&open, &mut known))
    }
}

/// Encerra uma conexão do próprio usuário.
pub fn end_own(id: ProcessId) -> Result<(), ServerError> {
    system::end_own(id)
}

/// Encerra qualquer conexão com o servidor. Só um administrador consegue.
pub fn end_any(id: ProcessId, ports: &[u16]) -> Result<(), ServerError> {
    let system = processes(ProcessesToUpdate::All);
    let open = sockets(TcpState::Established, ports)?;
    // Entre a lista e o clique, o número pode ter passado a outro programa.
    let process = system
        .process(Pid::from_u32(id.pid))
        .filter(|p| is_server(p) && is_same(p, id) && system::attends(p, &system, &open))
        .ok_or(ServerError::Gone)?;
    system::terminate(process).map_err(ServerError::Failed)
}

/// Os dois relógios podem arredondar o início para segundos diferentes.
pub(super) fn is_same(process: &Process, id: ProcessId) -> bool {
    id.started == 0 || process.start_time() == 0 || process.start_time().abs_diff(id.started) <= 1
}
