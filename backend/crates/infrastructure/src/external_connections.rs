//! Conexões SSH de outros programas, achadas pelos processos e pelas conexões TCP do sistema.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;

use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
use sshm_application::ports::{
    ExternalConnections, ExternalError, ExternalProcess, OpenedBy, ProcessId,
};
use sshm_domain::external::{
    SSH_PORT, SshClient, SshDestination, is_ssh_service, opener, program_name,
};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

/// Um ciclo entre processos não deveria existir, mas números reaproveitados enganam.
const MAX_ANCESTORS: usize = 32;

pub struct SystemConnections;

impl ExternalConnections for SystemConnections {
    fn list(&self) -> Result<Vec<ExternalProcess>, ExternalError> {
        let remotes = outgoing()?;
        let mut system = System::new();
        let basic = ProcessRefreshKind::nothing().without_tasks();
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, basic);
        let me = Pid::from_u32(std::process::id());
        let mut chosen: Vec<_> = system
            .processes()
            .iter()
            .filter(|(pid, process)| **pid != me && is_candidate(process, &remotes))
            .map(|(pid, _)| *pid)
            .collect();
        // O `ssh` abre outro para passar por um servidor intermediário; os dois são uma conexão.
        let clients: HashSet<_> = chosen
            .iter()
            .copied()
            .filter(|p| is_client(&system, *p))
            .collect();
        chosen.retain(|pid| {
            let parent = system.process(*pid).and_then(Process::parent);
            !(clients.contains(pid) && parent.is_some_and(|p| clients.contains(&p)))
        });
        if chosen.is_empty() {
            return Ok(Vec::new());
        }
        // Os detalhes custam mais, e só interessam os destes poucos.
        let mut wanted = chosen.clone();
        wanted.push(me);
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&wanted), false, details());
        let found = chosen.iter().filter_map(|pid| {
            let process = system.process(*pid)?;
            Some(describe(&system, process, &remotes, me))
        });
        Ok(found.collect())
    }

    fn end(&self, id: ProcessId) -> Result<(), ExternalError> {
        let remotes = outgoing()?;
        let pid = Pid::from_u32(id.pid);
        let me = Pid::from_u32(std::process::id());
        let mut system = System::new();
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid, me]), true, details());
        // Entre a lista e o clique, o número pode ter passado a outro programa.
        let process = system
            .process(pid)
            .filter(|p| pid != me && p.start_time() == id.started && is_candidate(p, &remotes))
            .ok_or(ExternalError::Gone)?;
        if !is_mine(&system, process, me) {
            return Err(ExternalError::Denied);
        }
        // Onde existe, o pedido educado deixa o programa devolver o terminal como estava.
        let ended = process
            .kill_with(Signal::Term)
            .unwrap_or_else(|| process.kill());
        if ended {
            Ok(())
        } else {
            Err(ExternalError::Denied)
        }
    }
}

fn details() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .without_tasks()
        .with_cmd(UpdateKind::Always)
        .with_user(UpdateKind::Always)
}

/// Com quem cada processo está conectado, sem contar quem se conectou a ele.
fn outgoing() -> Result<HashMap<u32, Vec<SocketAddr>>, ExternalError> {
    let families = AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6;
    let sockets = get_sockets_info(families, ProtocolFlags::TCP)
        .map_err(|e| ExternalError::Unavailable(e.to_string()))?;
    let mut listening = HashSet::new();
    let mut open = Vec::new();
    for socket in sockets {
        let ProtocolSocketInfo::Tcp(tcp) = socket.protocol_socket_info else {
            continue;
        };
        for pid in socket.associated_pids {
            match tcp.state {
                TcpState::Listen => {
                    listening.insert((pid, tcp.local_port));
                }
                TcpState::Established => open.push((pid, tcp.clone())),
                _ => {}
            }
        }
    }
    let mut found: HashMap<u32, Vec<SocketAddr>> = HashMap::new();
    for (pid, tcp) in open {
        if !listening.contains(&(pid, tcp.local_port)) {
            let remote = SocketAddr::new(tcp.remote_addr.to_canonical(), tcp.remote_port);
            let remotes = found.entry(pid).or_default();
            if !remotes.contains(&remote) {
                remotes.push(remote);
            }
        }
    }
    Ok(found)
}

fn name(process: &Process) -> String {
    process.name().to_string_lossy().into_owned()
}

fn is_client(system: &System, pid: Pid) -> bool {
    let process = system.process(pid);
    process.is_some_and(|p| SshClient::of(&name(p)).is_some())
}

fn is_candidate(process: &Process, remotes: &HashMap<u32, Vec<SocketAddr>>) -> bool {
    let name = name(process);
    let to_ssh = || {
        let remotes = remotes.get(&process.pid().as_u32());
        remotes.is_some_and(|r| r.iter().any(|a| a.port() == SSH_PORT))
    };
    !is_ssh_service(&name) && (SshClient::of(&name).is_some() || to_ssh())
}

fn is_mine(system: &System, process: &Process, me: Pid) -> bool {
    let user = process.user_id();
    user.is_some() && user == system.process(me).and_then(Process::user_id)
}

fn describe(
    system: &System,
    process: &Process,
    remotes: &HashMap<u32, Vec<SocketAddr>>,
    me: Pid,
) -> ExternalProcess {
    let file = name(process);
    let client = SshClient::of(&file);
    let destination = client.and_then(|client| {
        let arguments = process.cmd().iter().skip(1);
        let arguments: Vec<_> = arguments
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        SshDestination::from_arguments(client, &arguments)
    });
    let mut remotes = remotes
        .get(&process.pid().as_u32())
        .cloned()
        .unwrap_or_default();
    // De um programa qualquer, só interessa o que parece SSH.
    if client.is_none() {
        remotes.retain(|r| r.port() == SSH_PORT);
    }
    ExternalProcess {
        id: ProcessId {
            pid: process.pid().as_u32(),
            started: process.start_time(),
        },
        program: program_name(&file),
        windowed: !matches!(client, Some(SshClient::OpenSsh | SshClient::Plink)),
        opened_by: opened_by(system, process, me),
        destination,
        remotes,
        mine: is_mine(system, process, me),
    }
}

fn opened_by(system: &System, process: &Process, me: Pid) -> OpenedBy {
    let mut ancestors = Vec::new();
    let mut child = process;
    while ancestors.len() < MAX_ANCESTORS
        && let Some(parent) = child.parent().and_then(|p| system.process(p))
        // Se o pai já acabou, o número dele pode ser de um programa que começou depois.
        && parent.start_time() <= child.start_time()
    {
        if parent.pid() == me {
            return OpenedBy::ThisApp;
        }
        ancestors.push(name(parent));
        child = parent;
    }
    opener(ancestors.iter().map(String::as_str)).map_or(OpenedBy::User, OpenedBy::Program)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_is_not_ssh_is_never_ended() {
        let mut system = System::new();
        let me = Pid::from_u32(std::process::id());
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, details());
        assert!(is_mine(&system, system.process(me).unwrap(), me));
        let parent = system.process(me).unwrap().parent().unwrap();
        let started = system.process(parent).map_or(0, Process::start_time);
        let end = |pid: Pid, started| {
            SystemConnections.end(ProcessId {
                pid: pid.as_u32(),
                started,
            })
        };
        assert_eq!(end(parent, started), Err(ExternalError::Gone));
        assert_eq!(end(me, 0), Err(ExternalError::Gone));
    }

    /// Mostra o que há neste computador, e quanto custa ver.
    #[test]
    #[ignore = "depende do que está aberto no computador"]
    fn show_external_connections() {
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let found = SystemConnections.list().unwrap();
            println!("{} em {:?}", found.len(), start.elapsed());
        }
        for process in SystemConnections.list().unwrap() {
            println!("{process:?}");
        }
    }
}
