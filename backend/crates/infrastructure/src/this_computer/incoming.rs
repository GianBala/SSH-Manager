//! Quem está conectado ao servidor SSH deste computador.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
use sshm_application::ports::{Incoming, ProcessId, ServerError, SignIn};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::system;

/// Quanto esperar que o cliente feche a conexão depois que o shell termina. O aplicativo leva meio
/// segundo para concluir que ela continuava de pé, e a resposta dele ainda precisa chegar.
const GOODBYE: Duration = Duration::from_millis(1500);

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

/// Diz se um processo que aponta para um pai pode mesmo ser filho dele. O Windows reaproveita os
/// números, e os processos do próprio sistema apontam para um que já terminou: uma conexão que
/// receba esse número pareceria ser o pai deles.
pub(super) fn may_be_child(parent_started: u64, started: u64) -> bool {
    parent_started != 0 && started >= parent_started
}

/// Os filhos de um processo.
pub(super) fn children<'a>(
    system: &'a System,
    parent: &Process,
) -> impl Iterator<Item = &'a Process> {
    let (pid, started) = (parent.pid(), parent.start_time());
    system
        .processes()
        .values()
        .filter(move |p| p.parent() == Some(pid) && may_be_child(started, p.start_time()))
}

/// O que a pessoa abriu pela conexão: o shell, ou o programa que o substitui. O servidor usa mais de
/// um processo por conexão, e só o último deles abre o shell.
fn opened_by<'a>(system: &'a System, server: &Process) -> Vec<&'a Process> {
    let mut found = Vec::new();
    for process in children(system, server) {
        if is_server(process) {
            found.extend(opened_by(system, process));
        } else {
            found.push(process);
        }
    }
    found
}

fn is_open(server: &Process) -> bool {
    let (pid, started) = (server.pid(), server.start_time());
    let id = ProcessId {
        pid: pid.as_u32(),
        started,
    };
    let system = processes(ProcessesToUpdate::Some(&[pid]));
    system.process(pid).is_some_and(|p| is_same(p, id))
}

/// Termina primeiro o que a pessoa abriu e espera o cliente se despedir. Para ele, uma conexão que
/// some de repente é uma queda, que o aplicativo refaz sozinho. Um túnel de outro programa não tem o
/// que terminar aqui.
/// Devolve as conexões que continuam abertas.
pub(super) fn say_goodbye<'a>(system: &System, servers: Vec<&'a Process>) -> Vec<&'a Process> {
    let opened: Vec<_> = servers.iter().flat_map(|s| opened_by(system, s)).collect();
    if opened.is_empty() {
        return servers;
    }
    for process in opened {
        if let Err(error) = system::end_session(system, process) {
            log::warn!("o shell de uma conexão não terminou: {error}");
        }
    }
    let start = Instant::now();
    let mut left = servers;
    loop {
        left.retain(|server| is_open(server));
        if left.is_empty() || start.elapsed() >= GOODBYE {
            return left;
        }
        sleep(Duration::from_millis(50));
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
    let found: Vec<_> = found.collect();
    if found.is_empty() {
        return Err(ServerError::Gone);
    }
    let left = say_goodbye(&system, found);
    if left.is_empty() {
        return Ok(());
    }
    // Durante a espera, os números do que já terminou podem ter passado a outros programas.
    let system = processes(ProcessesToUpdate::All);
    for server in left {
        if let Some(process) = system.process(server.pid())
            && process.start_time() == server.start_time()
            && let Err(error) = system::terminate(&system, process)
            && is_open(process)
        {
            return Err(ServerError::Failed(error));
        }
    }
    Ok(())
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
    fn a_reused_number_does_not_make_a_child() {
        assert!(may_be_child(100, 100));
        assert!(may_be_child(100, 200));
        // Aberto antes do suposto pai, ou sem como saber.
        assert!(!may_be_child(100, 99));
        assert!(!may_be_child(100, 0));
        assert!(!may_be_child(0, 100));
    }

    /// Um shell com o nome do servidor faz o papel dos dois processos de uma conexão.
    #[cfg(unix)]
    #[test]
    fn ends_the_shell_before_the_connection() {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path().join("sshd-teste");
        std::os::unix::fs::symlink("/bin/sh", &server).unwrap();
        // O principal só termina depois do outro, e o outro, depois do que a pessoa abriu.
        let mut child = std::process::Command::new(&server)
            .args(["-c", "\"$0\" -c 'sleep 60 & wait' & wait"])
            .arg(&server)
            .spawn()
            .unwrap();
        let pid = Pid::from_u32(child.id());
        // Sem isto, o processo terminado continuaria na lista.
        let ended = std::thread::spawn(move || child.wait().unwrap());
        let start = Instant::now();
        let system = loop {
            let system = processes(ProcessesToUpdate::All);
            let opened = opened_by(&system, system.process(pid).unwrap());
            if opened.iter().any(|p| p.name() == "sleep") {
                assert_eq!(opened.len(), 1);
                break system;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            sleep(Duration::from_millis(20));
        };
        let server = system.process(pid).unwrap();
        assert!(is_open(server));
        assert!(say_goodbye(&system, vec![server]).is_empty());
        ended.join().unwrap();
        assert!(!is_open(server));
    }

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
