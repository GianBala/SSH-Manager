//! Quem está conectado ao servidor SSH deste computador.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};

use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
use sshm_application::ports::{Incoming, ProcessId, ServerError, SignIn};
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

/// Uma entrada, como o servidor a registrou.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Accepted {
    pub user: String,
    pub remote: SocketAddr,
    pub sign_in: Option<SignIn>,
}

/// `Accepted publickey for ana from 192.168.1.5 port 50022 ssh2: ED25519 SHA256:…`
pub(super) fn read_accepted(message: &str) -> Option<Accepted> {
    let (method, rest) = message.strip_prefix("Accepted ")?.split_once(" for ")?;
    let (before, after) = rest.rsplit_once(" port ")?;
    let (user, ip) = before.rsplit_once(" from ")?;
    // Em um endereço da rede local, `%` traz a placa de rede.
    let ip: IpAddr = ip.split('%').next()?.parse().ok()?;
    let mut details = after.split_whitespace();
    let port = details.next()?.parse().ok()?;
    let sign_in = match method {
        // Um certificado traz depois a impressão digital de quem o assinou.
        "publickey" => details
            .find(|word| word.starts_with("SHA256:"))
            .map(|fingerprint| SignIn::Key(fingerprint.to_owned())),
        "password" => Some(SignIn::Password),
        // É como o PAM pede a senha.
        _ if method.starts_with("keyboard-interactive") => Some(SignIn::Password),
        _ => None,
    };
    Some(Accepted {
        user: user.to_owned(),
        remote: SocketAddr::new(ip.to_canonical(), port),
        sign_in,
    })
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

/// Encerra quaisquer conexões com o servidor. Só um administrador consegue. As que já terminaram
/// não impedem as outras.
pub fn end_any(ids: &[ProcessId], ports: &[u16]) -> Result<(), ServerError> {
    let system = processes(ProcessesToUpdate::All);
    let open = sockets(TcpState::Established, ports)?;
    // Entre a lista e o clique, o número pode ter passado a outro programa.
    let found = ids.iter().filter_map(|id| {
        system
            .process(Pid::from_u32(id.pid))
            .filter(|p| is_server(p) && is_same(p, *id) && system::attends(p, &system, &open))
    });
    let mut ended = Err(ServerError::Gone);
    for process in found {
        system::terminate(process).map_err(ServerError::Failed)?;
        ended = Ok(());
    }
    ended
}

/// Os dois relógios podem arredondar o início para segundos diferentes.
pub(super) fn is_same(process: &Process, id: ProcessId) -> bool {
    id.started == 0 || process.start_time() == 0 || process.start_time().abs_diff(id.started) <= 1
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_someone_signed_in() {
        let sign_in = |message: &str| read_accepted(message).unwrap().sign_in;
        let key = |fingerprint: &str| Some(SignIn::Key(fingerprint.into()));
        let from = "for ana from 10.0.0.5 port 50 ssh2";
        assert_eq!(
            sign_in(&format!("Accepted publickey {from}: ED25519 SHA256:a+b/c")),
            key("SHA256:a+b/c")
        );
        let certificate = "ED25519-CERT SHA256:ana ID x (serial 0) CA ED25519 SHA256:empresa";
        assert_eq!(
            sign_in(&format!("Accepted publickey {from}: {certificate}")),
            key("SHA256:ana")
        );
        for method in ["password", "keyboard-interactive/pam"] {
            let message = format!("Accepted {method} {from}");
            assert_eq!(sign_in(&message), Some(SignIn::Password));
        }
        assert_eq!(sign_in(&format!("Accepted hostbased {from}")), None);
        assert_eq!(read_accepted(&format!("Failed password {from}")), None);
    }
}
