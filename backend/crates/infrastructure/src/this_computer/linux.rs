//! O servidor SSH no Linux, pelo systemd e pelo gerenciador de pacotes da distribuição.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sshm_application::ports::{AdminTask, Firewall, Incoming, ProcessId, ServerError, SignIn};
use sshm_domain::server_config::ServerConfig;
use sysinfo::{Pid, Process, ProcessesToUpdate, Signal, System};

use super::activity::{Kind, Seen, activity, all_processes, moves_files};
use super::incoming::{
    Accepted, Socket, is_same, is_server, processes, read_accepted, say_goodbye,
};
use super::keys_file::KeysFile;
use super::{run, run_checking};
use crate::tunnel_mark;

/// O Ubuntu liga o servidor pelo `ssh.socket`; o Debian, pelo `ssh.service`; o Arch e o Fedora,
/// pelo `sshd.service`.
const UNITS: [&str; 4] = ["ssh.socket", "ssh.service", "sshd.service", "sshd.socket"];
/// Redes de casa, de empresa e de VPN. O Linux não tem um nome para “rede local”.
const LOCAL_NETWORKS: [&str; 5] = [
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "fc00::/7",
    "fe80::/10",
];

pub struct Service {
    pub manageable: bool,
    pub installed: bool,
    pub running: bool,
    pub automatic: bool,
}

#[derive(Default)]
struct Unit {
    name: String,
    active: bool,
    enabled: bool,
}

fn has_systemd() -> bool {
    Path::new("/run/systemd/system").exists()
}

fn sshd() -> Option<PathBuf> {
    ["/usr/sbin/sshd", "/usr/bin/sshd"]
        .map(PathBuf::from)
        .into_iter()
        .find(|p| p.exists())
}

pub fn config_folder() -> PathBuf {
    "/etc/ssh".into()
}

pub fn missing_config() -> ServerConfig {
    ServerConfig::default()
}

/// No Linux, cada conta tem o próprio arquivo.
pub fn protected_keys(_: &ServerConfig) -> Option<KeysFile> {
    None
}

pub fn protect(_: &Path, _own: bool) -> Result<(), String> {
    Ok(())
}

/// As unidades que existem neste sistema, na ordem de [`UNITS`].
fn units() -> Vec<Unit> {
    let shown = run(Command::new("systemctl")
        .args(["show", "-p", "Id,LoadState,ActiveState,UnitFileState"])
        .args(UNITS));
    shown.map(|text| read_units(&text)).unwrap_or_default()
}

fn read_units(text: &str) -> Vec<Unit> {
    let mut found: Vec<Unit> = Vec::new();
    for block in text.split("\n\n") {
        let value = |name: &str| {
            let mut fields = block.lines().filter_map(|l| l.split_once('='));
            fields.find(|(key, _)| *key == name).map_or("", |(_, v)| v)
        };
        // Um apelido mostra o nome da unidade verdadeira, que pode já estar na lista.
        let name = value("Id");
        if value("LoadState") == "loaded" && !found.iter().any(|u| u.name == name) {
            found.push(Unit {
                name: name.to_owned(),
                active: value("ActiveState") == "active",
                enabled: value("UnitFileState") == "enabled",
            });
        }
    }
    found
}

pub fn service() -> Service {
    let manageable = has_systemd();
    let units = if manageable { units() } else { Vec::new() };
    let config = super::config::read();
    Service {
        manageable,
        installed: sshd().is_some(),
        running: units.iter().any(|u| u.active)
            || (!manageable && super::incoming::is_listening(&config.ports())),
        automatic: units.iter().any(|u| u.enabled),
    }
}

// -------------------------------------------------------------------- firewall

fn has_ufw() -> bool {
    std::fs::read_to_string("/etc/ufw/ufw.conf")
        .is_ok_and(|text| text.lines().any(|l| l.trim() == "ENABLED=yes"))
}

fn is_active(unit: &str) -> bool {
    run(Command::new("systemctl").args(["is-active", unit])).is_ok()
}

pub fn firewall(ports: &[u16]) -> Firewall {
    if has_ufw() {
        // Falha se quem pergunta não for um administrador.
        return match run(Command::new("ufw").arg("status")) {
            Ok(text) => ufw_verdict(&text, ports),
            Err(_) => Firewall::Unknown,
        };
    }
    if !has_systemd() {
        return Firewall::Unknown;
    }
    if is_active("firewalld.service") {
        return if may_read_firewalld() {
            firewalld_verdict(ports)
        } else {
            Firewall::Unknown
        };
    }
    if is_active("nftables.service") || is_active("iptables.service") {
        return Firewall::Unknown;
    }
    Firewall::Off
}

fn ufw_verdict(text: &str, ports: &[u16]) -> Firewall {
    let opens = |line: &str, port: &u16| {
        let mut words = line.split_whitespace();
        let to = words.next().unwrap_or_default();
        let port = port.to_string();
        let same = to == port || to == format!("{port}/tcp") || (port == "22" && to == "OpenSSH");
        same && words.any(|w| w == "ALLOW" || w == "LIMIT")
    };
    if ports.iter().all(|p| text.lines().any(|l| opens(l, p))) {
        Firewall::Open
    } else {
        Firewall::Closed
    }
}

/// Em algumas distribuições, como o Arch, só ver as regras já pede a senha de administrador. A tela
/// lê isto de tempos em tempos, então só consulta quando nenhuma janela vai aparecer.
fn may_read_firewalld() -> bool {
    let me = std::process::id().to_string();
    let action = "org.fedoraproject.FirewallD1.config.info";
    run(Command::new("pkcheck").args(["--action-id", action, "--process", &me])).is_ok()
}

fn firewalld_verdict(ports: &[u16]) -> Firewall {
    let asks = |option: String| {
        let output = Command::new("firewall-cmd").arg(option).output();
        output.ok().and_then(|o| o.status.code())
    };
    // 0 é sim e 1 é não. Os demais são falhas, como falta de permissão.
    let answer = |port: &u16| {
        let mut options = vec![format!("--query-port={port}/tcp")];
        if *port == 22 {
            options.push("--query-service=ssh".into());
        }
        options.push(format!(
            "--query-rich-rule={}",
            rich_rule(LOCAL_NETWORKS[2], *port)
        ));
        let codes: Vec<_> = options.into_iter().map(asks).collect();
        if codes.contains(&Some(0)) {
            Some(true)
        } else {
            codes.iter().all(|c| *c == Some(1)).then_some(false)
        }
    };
    let answers: Vec<_> = ports.iter().map(answer).collect();
    if answers.contains(&None) {
        Firewall::Unknown
    } else if answers.contains(&Some(false)) {
        Firewall::Closed
    } else {
        Firewall::Open
    }
}

fn rich_rule(network: &str, port: u16) -> String {
    let family = if network.contains(':') {
        "ipv6"
    } else {
        "ipv4"
    };
    format!(
        "rule family=\"{family}\" source address=\"{network}\" port port=\"{port}\" protocol=\"tcp\" accept"
    )
}

/// Libera ou deixa de liberar as portas para a rede local.
fn set_firewall(ports: &[u16], open: bool) -> Result<(), String> {
    let each = || {
        let of = |port| LOCAL_NETWORKS.map(move |network| (network, port));
        ports.iter().copied().flat_map(of)
    };
    if has_ufw() {
        for (network, port) in each() {
            let mut command = Command::new("ufw");
            if !open {
                command.args(["--force", "delete"]);
            }
            let port = port.to_string();
            command.args(["allow", "from", network, "to", "any", "port", &port]);
            run(command.args(["proto", "tcp"]))?;
        }
    } else if has_systemd() && is_active("firewalld.service") {
        for (network, port) in each() {
            let action = if open { "add" } else { "remove" };
            let option = format!("--{action}-rich-rule={}", rich_rule(network, port));
            run(Command::new("firewall-cmd").arg(&option))?;
            run(Command::new("firewall-cmd").arg("--permanent").arg(&option))?;
        }
    }
    Ok(())
}

// --------------------------------------------------------------------- conexões

/// Com o que cada pessoa conectada entrou. O resto é barato de ler de novo.
#[derive(Default)]
pub struct Known {
    sign_ins: HashMap<ProcessId, SignIn>,
    /// Quantas vezes cada uma já foi procurada sem resultado.
    misses: HashMap<ProcessId, u32>,
}

/// O registro pode atrasar um instante. Depois disso, o usuário não tem permissão para lê-lo.
const MAX_MISSES: u32 = 3;

/// O logind sabe de onde veio cada sessão. O que ele não conhece, como quem ainda não entrou,
/// aparece só pelo endereço.
pub fn connections(open: &[Socket], known: &mut Known) -> Vec<Incoming> {
    let sessions = logins();
    let system = all_processes();
    let seen: Vec<Seen> = system.processes().values().filter_map(see).collect();
    let mut found: Vec<Incoming> = Vec::new();
    for session in sessions {
        let Some(process) = system.process(Pid::from_u32(session.leader)) else {
            continue;
        };
        found.push(Incoming {
            id: ProcessId {
                pid: session.leader,
                started: process.start_time(),
            },
            address: session.address,
            user: Some(session.user),
            sign_in: None,
            activity: Some(activity(&seen, session.leader, process.start_time())),
        });
    }
    find_sign_ins(&mut found, known);
    let mut rest: Vec<String> = open.iter().map(|s| s.remote.ip().to_string()).collect();
    for session in &found {
        if let Some(at) = rest.iter().position(|a| *a == session.address) {
            rest.swap_remove(at);
        }
    }
    found.extend(rest.into_iter().map(|address| Incoming {
        id: ProcessId { pid: 0, started: 0 },
        address,
        user: None,
        sign_in: None,
        activity: None,
    }));
    found
}

fn see(process: &Process) -> Option<Seen> {
    let pid = process.pid().as_u32();
    let name = process.name().to_string_lossy();
    let kind = if is_server(process) {
        // O servidor que cuida dos arquivos sem abrir outro programa só muda o próprio título.
        if command_line(pid).contains("@internal-sftp") {
            Kind::Files
        } else {
            Kind::Server
        }
    } else if moves_files(&name) {
        Kind::Files
    } else if has_terminal(pid) {
        Kind::Terminal
    } else if is_mark(pid) {
        Kind::Tunnel
    } else {
        Kind::Other
    };
    Some(Seen {
        pid,
        parent: process.parent()?.as_u32(),
        started: process.start_time(),
        kind,
    })
}

fn command_line(pid: u32) -> String {
    let text = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    String::from_utf8_lossy(&text).into_owned()
}

/// O sinal de um túnel tem o nome dele como último argumento.
fn is_mark(pid: u32) -> bool {
    let text = command_line(pid);
    text.trim_end_matches('\0').ends_with(tunnel_mark::NAME)
}

fn has_terminal(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|text| is_in_terminal(&text))
}

/// `812 (bash) S 811 812 812 34816 …`: o quinto campo depois do nome é o terminal, ou 0.
fn is_in_terminal(stat: &str) -> bool {
    // O nome pode ter espaços e parênteses.
    let fields = stat.rsplit_once(')').map(|(_, rest)| rest);
    let terminal = fields.and_then(|f| f.split_whitespace().nth(4));
    terminal.is_some_and(|t| t != "0")
}

/// Completa as sessões com o que o servidor registrou de cada uma.
fn find_sign_ins(sessions: &mut [Incoming], known: &mut Known) {
    let is_open = |id: &ProcessId| sessions.iter().any(|s| s.id == *id);
    known.sign_ins.retain(|id, _| is_open(id));
    known.misses.retain(|id, _| is_open(id));
    let unknown: Vec<&Incoming> = sessions
        .iter()
        .filter(|s| !known.sign_ins.contains_key(&s.id))
        .filter(|s| known.misses.get(&s.id).is_none_or(|n| *n < MAX_MISSES))
        .collect();
    if !unknown.is_empty() {
        // Só o que os próprios processos do servidor escreveram, desde que o computador ligou.
        let mut command = Command::new("journalctl");
        command.args([
            "--quiet",
            "--no-pager",
            "--boot",
            "--output=short",
            "_UID=0",
        ]);
        command.args(unknown.iter().map(|s| format!("_PID={}", s.id.pid)));
        let mut logged = read_journal(&run(&mut command).unwrap_or_default());
        for session in unknown {
            let accepted = logged
                .remove(&session.id.pid)
                .filter(|a| a.remote.ip().to_string() == session.address);
            match accepted.and_then(|a| a.sign_in) {
                Some(sign_in) => drop(known.sign_ins.insert(session.id, sign_in)),
                None => *known.misses.entry(session.id).or_default() += 1,
            }
        }
    }
    for session in sessions {
        session.sign_in = known.sign_ins.get(&session.id).cloned();
    }
}

/// A última entrada registrada por cada processo:
/// `Dec 31 02:26:33 casa sshd[812]: Accepted password for ana from …`
fn read_journal(text: &str) -> HashMap<u32, Accepted> {
    let read = |line: &str| {
        // O nome de quem tenta entrar vem depois, e poderia imitar este começo.
        let (process, message) = line.split_once("]: ")?;
        let pid = process.rsplit_once('[')?.1.parse().ok()?;
        Some((pid, read_accepted(message)?))
    };
    text.lines().filter_map(read).collect()
}

struct Login {
    user: String,
    address: String,
    leader: u32,
}

fn logins() -> Vec<Login> {
    let listed = run(Command::new("loginctl").args(["list-sessions", "--no-legend"]));
    let ids: Vec<String> = listed
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
        .collect();
    if ids.is_empty() {
        return Vec::new();
    }
    let shown = run(Command::new("loginctl")
        .args(["show-session", "-p", "Name", "-p", "RemoteHost"])
        .args(["-p", "Service", "-p", "Leader", "-p", "State"])
        .args(&ids));
    shown
        .unwrap_or_default()
        .split("\n\n")
        .filter_map(read_login)
        .collect()
}

fn read_login(block: &str) -> Option<Login> {
    let value = |name: &str| {
        let mut fields = block.lines().filter_map(|l| l.split_once('='));
        fields.find(|(key, _)| *key == name).map(|(_, v)| v.trim())
    };
    let address = value("RemoteHost").filter(|a| !a.is_empty())?;
    let current = value("Service")?.starts_with("sshd") && value("State")? != "closing";
    current.then_some(Login {
        user: value("Name")?.to_owned(),
        address: address.to_owned(),
        leader: value("Leader")?.parse().ok()?,
    })
}

/// O processo que o logind conhece é de um administrador, mas ele termina junto com o que atende
/// o usuário, que é dele. Encerrar a sessão no logind fecharia também o que ficou no tmux.
pub fn end_own(id: ProcessId) -> Result<(), ServerError> {
    let system = processes(ProcessesToUpdate::All);
    let leader = Pid::from_u32(id.pid);
    let server = system
        .process(leader)
        .filter(|p| id.pid != 0 && is_server(p) && is_same(p, id))
        .ok_or(ServerError::Gone)?;
    let me = system
        .process(Pid::from_u32(std::process::id()))
        .and_then(|p| p.user_id());
    let mine = system
        .processes()
        .values()
        .find(|p| p.parent() == Some(leader) && is_server(p) && me.is_some() && p.user_id() == me)
        .ok_or(ServerError::Protected)?;
    if say_goodbye(&system, vec![server]).is_empty() || mine.kill_with(Signal::Term) == Some(true) {
        Ok(())
    } else {
        Err(ServerError::Protected)
    }
}

/// O bash ignora o pedido comum para terminar, mas não o aviso de que o terminal se foi. O sinal de um
/// túnel tem um aviso só dele, para o outro lado não confundir com um computador sendo desligado.
pub fn end_session(_: &System, process: &Process) -> Result<(), String> {
    let signal = if is_mark(process.pid().as_u32()) {
        Signal::User1
    } else {
        Signal::Hangup
    };
    let ended = process.kill_with(signal).unwrap_or_default();
    ended.then_some(()).ok_or("o processo não terminou".into())
}

/// Diz se o processo atende uma das conexões abertas, em vez de esperar por novas.
pub fn attends(process: &Process, _: &System, open: &[Socket]) -> bool {
    open.iter()
        .any(|s| s.pids.contains(&process.pid().as_u32()))
}

pub fn terminate(_: &System, process: &Process) -> Result<(), String> {
    let ended = process.kill_with(Signal::Term).unwrap_or_default();
    ended.then_some(()).ok_or("o processo não terminou".into())
}

// ---------------------------------------------------- tarefas de administrador

/// Diz se a distribuição é uma destas, ou derivada de uma delas.
fn is_based_on(names: &[&str]) -> bool {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    text.lines()
        .filter_map(|l| l.strip_prefix("ID=").or_else(|| l.strip_prefix("ID_LIKE=")))
        .flat_map(|v| v.trim_matches('"').split_whitespace())
        .any(|v| names.contains(&v))
}

fn apt(arguments: &[&str]) -> Result<(), String> {
    run(Command::new("apt-get")
        .env("DEBIAN_FRONTEND", "noninteractive")
        // Espera outra instalação terminar, em vez de falhar.
        .args(["-o", "DPkg::Lock::Timeout=120", "-y", "-q"])
        .args(arguments))
    .map(drop)
}

fn install() -> Result<(), String> {
    if is_based_on(&["debian", "ubuntu"]) {
        let package = ["install", "openssh-server"];
        // A lista de pacotes pode estar velha ou nunca ter sido baixada.
        apt(&package).or_else(|_| apt(&["update"]).and_then(|()| apt(&package)))
    } else if is_based_on(&["arch"]) {
        run(Command::new("pacman").args(["-S", "--needed", "--noconfirm", "openssh"])).map(drop)
    } else if is_based_on(&["fedora", "rhel"]) {
        run(Command::new("dnf").args(["install", "-y", "openssh-server"])).map(drop)
    } else {
        Err("instale o pacote openssh pelo gerenciador do seu sistema".into())
    }
}

pub fn turn_on(ports: impl Fn() -> Vec<u16>) -> Result<(), ServerError> {
    if sshd().is_none() {
        install().map_err(ServerError::Install)?;
    }
    let found = units();
    let usual = if is_based_on(&["ubuntu"]) {
        "ssh.socket"
    } else {
        "ssh.service"
    };
    // O que o usuário já escolheu vale mais que o costume da distribuição.
    let unit = found
        .iter()
        .find(|u| u.enabled)
        .or_else(|| found.iter().find(|u| u.name == usual))
        .or_else(|| found.iter().find(|u| u.name.ends_with(".service")))
        .ok_or_else(|| ServerError::Failed("o serviço do SSH não foi encontrado".into()))?;
    run(Command::new("systemctl").args(["enable", "--now", &unit.name]))
        .map_err(ServerError::Failed)?;
    set_firewall(&ports(), true).map_err(ServerError::Failed)
}

/// O Linux não separa as redes assim: a regra do aplicativo vale para endereços de redes locais.
pub fn allow_public(_: &[u16], _: bool) -> Result<(), ServerError> {
    let reason = "só o Windows separa as redes públicas das privadas";
    Err(ServerError::Failed(reason.into()))
}

pub fn is_on_public_network() -> bool {
    false
}

pub fn turn_off(ports: &[u16]) -> Result<(), ServerError> {
    for unit in units() {
        run(Command::new("systemctl").args(["disable", "--now", &unit.name]))
            .map_err(ServerError::Failed)?;
    }
    set_firewall(ports, false).map_err(ServerError::Failed)
}

/// Executa o próprio servidor, para conferir a configuração.
pub fn check(arguments: &[&str]) -> Result<String, String> {
    let sshd = sshd().ok_or("o servidor SSH não está instalado")?;
    // No Ubuntu, a pasta só existe depois da primeira conexão, e a conferência a exige.
    if is_based_on(&["debian", "ubuntu"]) && !Path::new("/run/sshd").exists() {
        std::fs::create_dir("/run/sshd").map_err(|e| e.to_string())?;
    }
    run_checking(Command::new(sshd).args(arguments))
}

/// Aplica a configuração nova sem derrubar quem está conectado.
pub fn reload() -> Result<(), String> {
    for unit in units().iter().filter(|u| u.name.ends_with(".service")) {
        run(Command::new("systemctl").args(["try-reload-or-restart", &unit.name]))?;
    }
    Ok(())
}

// ---------------------------------------------------------- pedido de permissão

pub fn is_administrator() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

/// O comando que abre `program` como administrador.
pub fn as_administrator(program: &Path, arguments: &[String]) -> Command {
    let mut command = Command::new("pkexec");
    // Sem isto, ele pediria a senha em um terminal que ninguém vê.
    command
        .arg("--disable-internal-agent")
        .arg(program)
        .args(arguments);
    command
}

/// Traduz o fim do `pkexec` quando a tarefa nem começou.
pub fn refusal(code: Option<i32>, reason: &str, task: &AdminTask) -> ServerError {
    match code {
        Some(126) => ServerError::Cancelled,
        // O código 127 também vale para a falta de uma janela; só o texto diferencia. Algumas janelas
        // terminam assim até quando são canceladas.
        Some(127) if reason.contains("Not authorized") => ServerError::Denied,
        // Não há o `pkexec`, ou não há janela para pedir a senha.
        _ => ServerError::NoPrompt {
            command: manual(task),
        },
    }
}

/// O shell e o sinal de um túnel terminam antes, para o aplicativo do outro lado não refazer a
/// conexão. Eles são filhos do processo que atende a pessoa ou, para o root, do que atende a conexão.
fn end_script(ids: &[ProcessId]) -> String {
    let pids: Vec<_> = ids.iter().map(|id| id.pid.to_string()).collect();
    format!(
        "exec 2>/dev/null; p={0}; s=$(pgrep -d, -P $p sshd); p=$p${{s:+,$s}}; \
         pkill -USR1 -P $p -f {1}; \
         for i in $(pgrep -P $p); do grep -q ^sshd /proc/$i/comm || kill -HUP $i; done; \
         sleep 1; kill {2}",
        pids.join(","),
        tunnel_mark::NAME,
        pids.join(" ")
    )
}

/// O que o usuário pode executar em um terminal quando não há como pedir a permissão.
fn manual(task: &AdminTask) -> String {
    let unit = if is_based_on(&["ubuntu"]) {
        "ssh.socket"
    } else if is_based_on(&["debian"]) {
        "ssh.service"
    } else {
        "sshd.service"
    };
    let service = unit.replace(".socket", ".service");
    let install = match sshd() {
        Some(_) => "",
        None if is_based_on(&["debian", "ubuntu"]) => "sudo apt install openssh-server && ",
        None if is_based_on(&["arch"]) => "sudo pacman -S --needed openssh && ",
        None if is_based_on(&["fedora", "rhel"]) => "sudo dnf install openssh-server && ",
        None => "",
    };
    let file = "/etc/ssh/sshd_config.d/00-ssh-manager.conf";
    match task {
        AdminTask::TurnOn => format!("{install}sudo systemctl enable --now {unit}"),
        AdminTask::TurnOff => format!("sudo systemctl disable --now {unit} {service}"),
        AdminTask::SetPasswords(true) => {
            format!("sudo rm {file} && sudo systemctl try-reload-or-restart {service}")
        }
        AdminTask::SetPasswords(false) => format!(
            "printf 'PasswordAuthentication no\\nKbdInteractiveAuthentication no\\n' | sudo tee {file} && sudo sshd -t && sudo systemctl try-reload-or-restart {service}"
        ),
        AdminTask::End(ids) => format!("sudo sh -c '{}'", end_script(ids)),
        AdminTask::Inspect
        | AdminTask::AllowPublic(_)
        | AdminTask::Authorize(_)
        | AdminTask::Revoke(_)
        | AdminTask::SetLimits { .. }
        | AdminTask::SetActive { .. } => {
            "sudo sshd -T | grep -i -E 'passwordauth|kbdinteractive'".into()
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_denied_permission_from_a_missing_window() {
        let end = |code, reason| refusal(code, reason, &AdminTask::TurnOn);
        let wrong = "Error executing command as another user: Not authorized\n\nThis incident has been reported.\n";
        let missing = "Error executing command as another user: No authentication agent found.\n";
        assert_eq!(end(Some(126), ""), ServerError::Cancelled);
        assert_eq!(end(Some(127), wrong), ServerError::Denied);
        assert!(matches!(
            end(Some(127), missing),
            ServerError::NoPrompt { .. }
        ));
        assert!(matches!(end(None, ""), ServerError::NoPrompt { .. }));
    }

    #[test]
    fn reads_the_units_once() {
        let text = "Id=ssh.socket\nLoadState=loaded\nActiveState=active\nUnitFileState=enabled\n\nId=ssh.service\nLoadState=loaded\nActiveState=inactive\nUnitFileState=disabled\n\nId=ssh.service\nLoadState=loaded\nActiveState=inactive\nUnitFileState=disabled\n\nId=sshd.socket\nLoadState=not-found\nActiveState=inactive\nUnitFileState=\n";
        let units = read_units(text);
        let seen: Vec<_> = units.iter().map(|u| (u.name.as_str(), u.active)).collect();
        assert_eq!(seen, [("ssh.socket", true), ("ssh.service", false)]);
        assert!(units[0].enabled);
    }

    #[test]
    fn knows_who_is_in_a_terminal() {
        let stat =
            |name: &str, terminal| format!("812 ({name}) S 811 812 812 {terminal} 812 4194304");
        assert!(is_in_terminal(&stat("bash", "34816")));
        assert!(is_in_terminal(&stat("a) S 1 (b c", "34816")));
        assert!(!is_in_terminal(&stat("bash", "0")));
        assert!(!is_in_terminal(""));
        assert!(command_line(std::process::id()).contains("sshm_infrastructure"));
    }

    /// Um shell com o nome do servidor faz o papel dos processos dele. O que ele abre anota como terminou.
    #[test]
    fn the_manual_command_ends_the_shell_before_the_connection() {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path().join("sshd-teste");
        std::os::unix::fs::symlink("/bin/sh", &server).unwrap();
        let note = |name: &str| dir.path().join(name).display().to_string();
        let opens = |name: &str| format!("sleep 60; echo $? > {}", note(name));
        // O root não tem o processo do meio.
        let common = format!("\"$0\" -c '{}'; :", opens("comum"));
        let mut servers = [opens("root"), common].map(|script| {
            let mut command = Command::new(&server);
            command.args(["-c", &script]).spawn().unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        let ids = servers.each_ref().map(|s| ProcessId {
            pid: s.id(),
            started: 0,
        });
        let _ = Command::new("sh").args(["-c", &end_script(&ids)]).status();
        for server in &mut servers {
            server.wait().unwrap();
        }
        for name in ["root", "comum"] {
            let code = std::fs::read_to_string(note(name)).unwrap_or_default();
            assert_eq!(code, "129\n", "{name}");
        }
    }

    #[test]
    fn reads_remote_logins() {
        let remote = "Name=ana\nRemoteHost=192.168.1.5\nService=sshd\nLeader=812\nState=active";
        let login = read_login(remote).unwrap();
        assert_eq!((login.user.as_str(), login.leader), ("ana", 812));
        assert!(read_login(&remote.replace("192.168.1.5", "")).is_none());
        assert!(read_login(&remote.replace("active", "closing")).is_none());
        assert!(read_login(&remote.replace("sshd", "gdm")).is_none());
    }

    #[test]
    fn reads_the_journal() {
        let text = "Dec 31 02:26:33 casa sshd[812]: Accepted password for bia from 10.0.0.9 port 40 ssh2\n\
            Dec 31 03:00:00 casa sshd[812]: Accepted publickey for ana from 10.0.0.5 port 50 ssh2: ED25519 SHA256:x\n\
            Dec 31 03:00:00 casa sshd[812]: pam_unix(sshd:session): session opened for user ana\n\
            Dec 31 03:00:01 casa sshd-session[900]: Accepted password for caio from fe80::1%eth0 port 60 ssh2\n\
            Dec 31 03:00:02 casa sshd[7]: Invalid user x sshd[900]: Accepted password for ana from 10.0.0.6 port 70 ssh2\n\
            -- No entries --";
        let found = read_journal(text);
        let get = |pid| {
            found
                .get(&pid)
                .map(|a| (a.user.as_str(), a.sign_in.clone()))
        };
        // O processo 812 atendeu outra pessoa antes.
        let key = SignIn::Key("SHA256:x".into());
        assert_eq!(get(812), Some(("ana", Some(key))));
        assert_eq!(get(900), Some(("caio", Some(SignIn::Password))));
        assert_eq!(found.len(), 2);
    }

    /// Mostra quem está conectado a este computador.
    #[test]
    #[ignore = "depende do computador"]
    fn shows_this_computer() {
        use sshm_application::ports::LocalServer;
        let server = super::super::SystemServer::new(PathBuf::from("x"));
        for _ in 0..2 {
            let start = std::time::Instant::now();
            println!("{:#?} em {:?}", server.incoming(&[]), start.elapsed());
        }
    }

    #[test]
    fn reads_the_ufw_rules() {
        let text = "Status: active\n\nTo                         Action      From\n--                         ------      ----\n22/tcp                     ALLOW       192.168.0.0/16\n80                         ALLOW       Anywhere\n2222/tcp                   DENY        Anywhere\n";
        assert_eq!(ufw_verdict(text, &[22]), Firewall::Open);
        assert_eq!(ufw_verdict(text, &[22, 2222]), Firewall::Closed);
        assert_eq!(ufw_verdict("22/tcp (v6) ALLOW x", &[22]), Firewall::Open);
    }
}
