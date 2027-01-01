//! O servidor SSH no Windows: o OpenSSH que vem com o sistema, como recurso opcional.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use sshm_application::ports::{AdminTask, Firewall, Incoming, ProcessId, ServerError, SignIn};
use sshm_domain::server_config::ServerConfig;
use sysinfo::{Pid, Process, ProcessesToUpdate, System};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

use super::activity::{Kind, Seen, activity, all_processes, moves_files};
use super::incoming::{Accepted, Socket, children, is_server, processes, read_accepted};
use super::keys_file::KeysFile;
use super::{run, run_checking};
use crate::tunnel_mark;

const SERVICE: &str = r"SYSTEM\CurrentControlSet\Services\sshd";
const FIREWALL: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
const AUTOMATIC: u32 = 2;
/// Em uma rede pública, como a de um café, quem está por perto é desconhecido.
const TRUSTED_PROFILES: &str = "Domain,Private";
/// A regra que vem com o recurso do Windows.
const SYSTEM_RULE: &str = "OpenSSH-Server-In-TCP";
/// Nome da regra criada pelo aplicativo, a única que ele remove.
const RULE: &str = "SSH-Manager-In-TCP";
/// O grupo de administradores, com qualquer idioma do sistema.
const ADMINISTRATORS: &str = "S-1-5-32-544";

pub struct Service {
    pub manageable: bool,
    pub installed: bool,
    pub running: bool,
    pub automatic: bool,
}

fn variable(name: &str, usual: &str) -> PathBuf {
    std::env::var_os(name).map_or_else(|| usual.into(), PathBuf::from)
}

/// Caminho completo, para não executar outro programa de mesmo nome que esteja no `PATH`.
fn tool(name: &str) -> PathBuf {
    variable("SystemRoot", r"C:\Windows")
        .join("System32")
        .join(name)
}

fn powershell(script: &str) -> Command {
    let folder = tool(r"WindowsPowerShell\v1.0");
    let mut command = Command::new(folder.join("powershell.exe"));
    // A variável do usuário poderia apontar para módulos trocados.
    command.env("PSModulePath", folder.join("Modules"));
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
    ]);
    let settings = "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; \
                    [Console]::OutputEncoding=[Text.Encoding]::UTF8;";
    command.args([
        "-Command",
        &format!(
            "{settings} try {{ {script} }} catch {{ [Console]::Out.WriteLine($_.Exception.Message); exit 1 }}"
        ),
    ]);
    command
}

fn machine(path: &str) -> std::io::Result<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path)
}

pub fn config_folder() -> PathBuf {
    variable("ProgramData", r"C:\ProgramData").join("ssh")
}

/// O arquivo só surge quando o servidor liga pela primeira vez, já com a regra dos administradores.
pub fn missing_config() -> ServerConfig {
    ServerConfig::windows_default()
}

/// Para uma conta de administrador, o servidor lê um arquivo que vale para todas elas.
pub fn protected_keys(config: &ServerConfig) -> Option<KeysFile> {
    (config.admin_keys && belongs_to_administrators())
        .then(|| KeysFile::protected(config_folder().join("administrators_authorized_keys")))
}

/// Mesmo sem a permissão ativa, a conta continua no grupo.
fn belongs_to_administrators() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let groups = run(Command::new(tool("whoami.exe")).args(["/groups", "/fo", "csv"]));
        groups.is_ok_and(|text| text.contains(ADMINISTRATORS))
    })
}

/// O servidor ignora o arquivo se mais alguém puder alterá-lo. É preciso repetir a cada gravação,
/// porque o arquivo trocado herda o acesso da pasta. `own` é o da própria conta.
pub fn protect(path: &Path, own: bool) -> Result<(), String> {
    let icacls = || Command::new(tool("icacls.exe"));
    let mut allow = icacls();
    allow.arg(path).args(["/inheritance:r", "/grant"]);
    allow.arg("*S-1-5-18:F");
    allow.arg(format!("*{ADMINISTRATORS}:F"));
    if own {
        let variable = |name| std::env::var(name).map_err(|_| format!("falta a variável {name}"));
        let (domain, name) = (variable("USERDOMAIN")?, variable("USERNAME")?);
        allow.arg(format!("{domain}\\{name}:F"));
    }
    run(icacls().arg(path).arg("/reset"))?;
    run(&mut allow).map(drop)
}

pub fn service() -> Service {
    let service = machine(SERVICE);
    let start = service
        .as_ref()
        .ok()
        .and_then(|s| s.get_value("Start").ok());
    Service {
        manageable: true,
        installed: service.is_ok(),
        // `sc` traduz os rótulos, mas não os estados.
        running: service.is_ok()
            && run(Command::new(tool("sc.exe")).args(["query", "sshd"]))
                .is_ok_and(|text| text.contains("RUNNING")),
        automatic: start == Some(AUTOMATIC),
    }
}

// -------------------------------------------------------------------- firewall

pub fn firewall(ports: &[u16]) -> Firewall {
    let Ok(policy) = machine(FIREWALL) else {
        return Firewall::Unknown;
    };
    let is_on = |profile: &str| {
        let profile = policy.open_subkey(profile);
        profile.is_ok_and(|p| {
            p.get_value::<u32, _>("EnableFirewall")
                .is_ok_and(|v| v != 0)
        })
    };
    let (public, private) = (is_on("PublicProfile"), is_on("StandardProfile"));
    if !public && !private {
        return Firewall::Off;
    }
    let Ok(rules) = policy.open_subkey("FirewallRules") else {
        return Firewall::Unknown;
    };
    let rules: Vec<String> = rules
        .enum_values()
        .flatten()
        .map(|(_, value)| value.to_string())
        .collect();
    let covers = |profile| {
        let opens = |port: &u16| rules.iter().any(|r| rule_opens(r, *port, profile));
        ports.iter().all(opens)
    };
    match (!public || covers("Public"), !private || covers("Private")) {
        (true, true) => Firewall::Open,
        (false, false) => Firewall::Closed,
        (false, true) => Firewall::Private,
        (true, false) => Firewall::Partial,
    }
}

/// Se a rede por onde este computador acessa a internet está marcada como pública. As demais, como
/// as de máquinas virtuais, quase sempre são públicas e não dizem nada.
pub fn is_on_public_network() -> bool {
    let script = "Get-NetConnectionProfile | Where-Object { $_.NetworkCategory -eq 'Public' -and \
                  ($_.IPv4Connectivity -eq 'Internet' -or $_.IPv6Connectivity -eq 'Internet') } | \
                  ForEach-Object { 'publica' }";
    run(&mut powershell(script)).is_ok_and(|text| text.contains("publica"))
}

/// Uma regra é uma lista de `Campo=valor`, e o que ela não cita vale para tudo.
fn rule_opens(rule: &str, port: u16, profile: &str) -> bool {
    let rule = rule.trim_matches('"');
    let values = |name: &str| -> Vec<&str> {
        let fields = rule.split('|').filter_map(|f| f.split_once('='));
        fields.filter(|(k, _)| *k == name).map(|(_, v)| v).collect()
    };
    let is = |name: &str, wanted: &str| values(name) == [wanted];
    let any_or = |name: &str, wanted: &str| {
        let found = values(name);
        found.is_empty() || found.contains(&wanted)
    };
    is("Action", "Allow")
        && is("Active", "TRUE")
        && is("Dir", "In")
        && any_or("Protocol", "6")
        && any_or("LPort", &port.to_string())
        && any_or("Profile", profile)
        && values("App")
            .iter()
            .all(|a| a.to_lowercase().ends_with("sshd.exe"))
        && (!values("LPort").is_empty() || !values("App").is_empty())
}

// --------------------------------------------------------------------- conexões

/// Quem entrou por uma conexão, e o processo que atende a pessoa.
#[derive(Clone)]
struct Login {
    user: String,
    pid: u32,
    started: u64,
    sign_in: Option<SignIn>,
}

/// O que o registro do servidor disse de cada conexão aberta.
#[derive(Default)]
pub struct Known {
    logins: HashMap<SocketAddr, Login>,
    /// Quantas vezes cada uma já foi procurada sem resultado.
    misses: HashMap<SocketAddr, u32>,
    /// Quando começou cada processo aberto pelas conexões, pelo número dele e do pai.
    started: HashMap<(u32, u32), u64>,
}

/// O servidor encerra em dois minutos quem não entra. Depois disso, não há o que esperar.
const MAX_MISSES: u32 = 45;

/// Quem ainda não entrou aparece só pelo endereço.
pub fn connections(open: &[Socket], known: &mut Known) -> Vec<Incoming> {
    let is_open = |remote: &SocketAddr| open.iter().any(|s| s.remote == *remote);
    known.logins.retain(|remote, _| is_open(remote));
    known.misses.retain(|remote, _| is_open(remote));
    let unknown: Vec<SocketAddr> = open
        .iter()
        .map(|s| s.remote)
        .filter(|r| !known.logins.contains_key(r))
        .filter(|r| known.misses.get(r).is_none_or(|n| *n < MAX_MISSES))
        .collect();
    if !unknown.is_empty() {
        let found = logins();
        for remote in unknown {
            match found.get(&remote) {
                Some(login) => drop(known.logins.insert(remote, login.clone())),
                None => *known.misses.entry(remote).or_default() += 1,
            }
        }
    }
    let seen = opened(known);
    let describe = |socket: &Socket| {
        let login = known.logins.get(&socket.remote);
        Incoming {
            id: ProcessId {
                pid: login.map_or(0, |l| l.pid),
                started: login.map_or(0, |l| l.started),
            },
            address: socket.remote.ip().to_string(),
            user: login.map(|l| l.user.clone()),
            sign_in: login.and_then(|l| l.sign_in.clone()),
            activity: login
                .zip(seen.as_ref())
                .map(|(l, seen)| activity(seen, l.pid, l.started)),
        }
    };
    open.iter().map(describe).collect()
}

/// Os processos abaixo dos que atendem as conexões. `None` se o Windows não disser quando começaram:
/// sem isso, um número reaproveitado passaria por filho de uma conexão.
fn opened(known: &mut Known) -> Option<Vec<Seen>> {
    let system = all_processes();
    let mut family: Vec<u32> = known.logins.values().map(|l| l.pid).collect();
    let mut seen = Vec::new();
    let mut next = 0;
    while let Some(parent) = family.get(next).copied() {
        next += 1;
        for process in system.processes().values() {
            let pid = process.pid().as_u32();
            if process.parent() == Some(Pid::from_u32(parent)) && !family.contains(&pid) {
                family.push(pid);
                seen.push(Seen {
                    pid,
                    parent,
                    started: process.start_time(),
                    kind: kind(process),
                });
            }
        }
    }
    let is_here = |id: &(u32, u32)| seen.iter().any(|s| (s.pid, s.parent) == *id);
    known.started.retain(|id, _| is_here(id));
    // Quem não é administrador não vê isso nos processos do servidor, a não ser perguntando ao WMI,
    // que demora. Cada processo é perguntado uma vez só.
    let unknown: Vec<(u32, u32)> = seen
        .iter()
        .filter(|s| s.started == 0)
        .map(|s| (s.pid, s.parent))
        .filter(|id| !known.started.contains_key(id))
        .collect();
    if !unknown.is_empty() {
        let found = started(&unknown)?;
        // O que já terminou fica com 0, e não é mais procurado.
        let found = unknown
            .into_iter()
            .map(|id| (id, found.get(&id).copied().unwrap_or(0)));
        known.started.extend(found);
    }
    for process in seen.iter_mut().filter(|s| s.started == 0) {
        let id = (process.pid, process.parent);
        process.started = known.started.get(&id).copied().unwrap_or(0);
    }
    Some(seen)
}

fn kind(process: &Process) -> Kind {
    let name = process.name().to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    if is_server(process) {
        Kind::Server
    } else if moves_files(name) {
        Kind::Files
    } else if name == tunnel_mark::WINDOWS_PROGRAM {
        Kind::Tunnel
    // O servidor abre o shell por dentro de um terminal do Windows, ou do dele, nos mais antigos.
    } else if ["conhost", "openconsole", "ssh-shellhost"].contains(&name) {
        Kind::Terminal
    } else {
        Kind::Other
    }
}

fn started(ids: &[(u32, u32)]) -> Option<HashMap<(u32, u32), u64>> {
    let filter: Vec<_> = ids.iter().map(|(p, _)| format!("ProcessId={p}")).collect();
    let script = format!(
        "Get-CimInstance Win32_Process -Filter '{}' | Where-Object CreationDate | ForEach-Object {{ \
         \"$($_.ProcessId) $($_.ParentProcessId) $(([DateTimeOffset]$_.CreationDate).ToUnixTimeSeconds())\" }}",
        filter.join(" or ")
    );
    Some(read_started(&run(&mut powershell(&script)).ok()?))
}

fn read_started(text: &str) -> HashMap<(u32, u32), u64> {
    let read = |line: &str| {
        let mut fields = line.split_whitespace();
        let pid = fields.next()?.parse().ok()?;
        let parent = fields.next()?.parse().ok()?;
        Some(((pid, parent), fields.next()?.parse().ok()?))
    };
    text.lines().filter_map(read).collect()
}

/// O servidor registra cada entrada com o endereço e o processo que a atende. A lista do Windows só
/// mostra o processo principal, que é o mesmo para todas.
fn logins() -> HashMap<SocketAddr, Login> {
    let script = "Get-CimInstance Win32_Process -Filter \"Name like 'sshd%'\" | ForEach-Object { \
                  \"P $($_.ProcessId) $(([DateTimeOffset]$_.CreationDate).ToUnixTimeSeconds())\" }; \
                  Get-WinEvent -LogName 'OpenSSH/Operational' -MaxEvents 2000 -ErrorAction SilentlyContinue | \
                  Where-Object { $_.Properties[1].Value -like 'Accepted *' } | \
                  ForEach-Object { \"E $($_.ProcessId) $($_.Properties[1].Value)\" }";
    read_logins(&run(&mut powershell(script)).unwrap_or_default())
}

fn read_logins(text: &str) -> HashMap<SocketAddr, Login> {
    let mut started: HashMap<u32, u64> = HashMap::new();
    let mut found = HashMap::new();
    for line in text.lines().map(str::trim) {
        let mut parts = line.splitn(3, ' ');
        let (Some(kind), Some(Ok(pid)), Some(rest)) =
            (parts.next(), parts.next().map(str::parse), parts.next())
        else {
            continue;
        };
        if kind == "P" {
            started.extend(rest.parse().ok().map(|time| (pid, time)));
        } else if let (Some(accepted), Some(started)) = (read_accepted(rest), started.get(&pid)) {
            let Accepted {
                user,
                remote,
                sign_in,
            } = accepted;
            // Os mais novos vêm primeiro, e a mesma porta pode ter servido a outra conexão antes.
            found.entry(remote).or_insert(Login {
                user,
                pid,
                started: *started,
                sign_in,
            });
        }
    }
    found
}

/// Diz se o processo atende alguém. O que espera por novas conexões é aberto pelo gerenciador de
/// serviços; os demais, por ele, que pode já ter sido reiniciado.
pub fn attends(process: &Process, system: &System, _: &[Socket]) -> bool {
    let parent = process.parent().and_then(|p| system.process(p));
    parent.is_none_or(|p| !p.name().eq_ignore_ascii_case("services.exe"))
}

/// Junto com o que a pessoa abriu. Cada conexão tem mais de um processo, e um só não a fecharia. A
/// lista é feita aqui, e não pelo `/T`, para nunca levar junto um processo que só parece filho.
pub fn terminate(system: &System, process: &Process) -> Result<(), String> {
    let mut family = vec![process];
    let mut next = 0;
    while let Some(parent) = family.get(next).copied() {
        family.extend(children(system, parent));
        next += 1;
    }
    let mut command = Command::new(tool("taskkill.exe"));
    command.arg("/F");
    for process in family {
        command.args(["/PID", &process.pid().to_string()]);
    }
    run(&mut command).map(drop)
}

/// O servidor abre o shell por dentro de um terminal do Windows, que termina com ele.
pub fn end_session(system: &System, process: &Process) -> Result<(), String> {
    terminate(system, process)
}

/// Os processos do servidor pertencem ao sistema, mesmo os que atendem o próprio usuário.
pub fn end_own(id: ProcessId) -> Result<(), ServerError> {
    let system = processes(ProcessesToUpdate::Some(&[Pid::from_u32(id.pid)]));
    if system.process(Pid::from_u32(id.pid)).is_some_and(is_server) {
        Err(ServerError::Protected)
    } else {
        Err(ServerError::Gone)
    }
}

// ---------------------------------------------------- tarefas de administrador

fn join(ports: &[u16]) -> String {
    let ports: Vec<_> = ports.iter().map(u16::to_string).collect();
    ports.join(",")
}

pub fn turn_on(ports: impl Fn() -> Vec<u16>) -> Result<(), ServerError> {
    if machine(SERVICE).is_err() {
        // A regra que vem com o recurso aceita qualquer origem; a nossa, só a rede local.
        let install = "$c = Get-WindowsCapability -Online -Name 'OpenSSH.Server*' | Select-Object -First 1; \
                      if (-not $c) { throw 'o Windows não oferece o recurso OpenSSH Server' }; \
                      try { Add-WindowsCapability -Online -Name $c.Name | Out-Null } catch { \
                      switch -Regex ('{0:x8}' -f $_.Exception.HResult) { \
                      '800f081f|800f0950' { throw 'o Windows não encontrou os arquivos do servidor; instale as atualizações do Windows, reinicie e tente de novo' } \
                      '800f0954|8024002e' { throw 'as configurações deste Windows impedem baixar o servidor; elas costumam ser definidas pela empresa' } \
                      '^8024|^80072e|^80072f' { throw 'o Windows não conseguiu baixar o servidor; confira a internet e tente de novo' } \
                      default { throw } } };";
        let script = format!(
            "{install} Get-NetFirewallRule -Name '{SYSTEM_RULE}' -ErrorAction SilentlyContinue | \
             Set-NetFirewallRule -RemoteAddress LocalSubnet -Profile {TRUSTED_PROFILES}"
        );
        run(&mut powershell(&script)).map_err(ServerError::Install)?;
        if machine(SERVICE).is_err() {
            let reason = "o Windows precisa ser reiniciado para terminar a instalação";
            return Err(ServerError::Install(reason.into()));
        }
    }
    run(&mut powershell(
        "Set-Service sshd -StartupType Automatic; Start-Service sshd",
    ))
    .map_err(ServerError::Failed)?;
    run(&mut powershell(&rule_script(&ports(), TRUSTED_PROFILES)))
        .map(drop)
        .map_err(ServerError::Failed)
}

/// Troca a regra do aplicativo por uma que vale nestes tipos de rede.
fn rule_script(ports: &[u16], profiles: &str) -> String {
    let ports = join(ports);
    format!(
        "Remove-NetFirewallRule -Name '{RULE}' -ErrorAction SilentlyContinue; \
         New-NetFirewallRule -Name '{RULE}' -DisplayName 'SSH Manager (servidor SSH)' \
         -Direction Inbound -Action Allow -Protocol TCP -LocalPort {ports} \
         -RemoteAddress LocalSubnet -Profile {profiles} | Out-Null"
    )
}

/// Barrar também vale para a regra do sistema, que sozinha manteria as redes públicas liberadas.
pub fn allow_public(ports: &[u16], allowed: bool) -> Result<(), ServerError> {
    let script = if allowed {
        rule_script(ports, "Any")
    } else {
        format!(
            "Get-NetFirewallRule -Name '{RULE}','{SYSTEM_RULE}' -ErrorAction SilentlyContinue | \
             Set-NetFirewallRule -Profile {TRUSTED_PROFILES}"
        )
    };
    run(&mut powershell(&script))
        .map(drop)
        .map_err(ServerError::Failed)
}

pub fn turn_off(_: &[u16]) -> Result<(), ServerError> {
    let script = format!(
        "Stop-Service sshd -Force; Set-Service sshd -StartupType Manual; \
         Remove-NetFirewallRule -Name '{RULE}' -ErrorAction SilentlyContinue"
    );
    run(&mut powershell(&script))
        .map(drop)
        .map_err(ServerError::Failed)
}

/// Executa o próprio servidor, para conferir a configuração.
pub fn check(arguments: &[&str]) -> Result<String, String> {
    let path: String = machine(SERVICE)
        .and_then(|s| s.get_value("ImagePath"))
        .map_err(|_| "o servidor SSH não está instalado")?;
    let program = expand(&path, &variable("SystemRoot", r"C:\Windows"));
    run_checking(Command::new(program).args(arguments))
}

/// O Windows guarda o caminho do serviço com a pasta do sistema por preencher.
fn expand(path: &str, root: &Path) -> String {
    path.trim_matches('"')
        .replace("%SystemRoot%", &root.to_string_lossy())
}

/// O serviço não relê a configuração. Reiniciá-lo não encerra as conexões abertas, que têm
/// processos próprios.
pub fn reload() -> Result<(), String> {
    let script = "if ((Get-Service sshd).Status -eq 'Running') { Restart-Service sshd -Force }";
    run(&mut powershell(script)).map(drop)
}

// ---------------------------------------------------------- pedido de permissão

/// O Windows não pergunta de novo a quem já tem a permissão, então não há por que distinguir.
pub fn is_administrator() -> bool {
    false
}

const REFUSED: i32 = 2;

/// O comando que abre `program` como administrador, pela janela de permissão do Windows.
pub fn as_administrator(program: &Path, arguments: &[String]) -> Command {
    let script = format!(
        "$i = New-Object Diagnostics.ProcessStartInfo $env:SSHM_PROGRAM; \
         $i.Arguments = $env:SSHM_ARGUMENTS; $i.Verb = 'runas'; $i.UseShellExecute = $true; \
         $i.WindowStyle = 'Hidden'; \
         try {{ $p = [Diagnostics.Process]::Start($i) }} \
         catch {{ if ($_.Exception.InnerException.NativeErrorCode -eq 1223) {{ exit {REFUSED} }}; throw }}; \
         $p.WaitForExit()"
    );
    let mut command = powershell(&script);
    command.env("SSHM_PROGRAM", program);
    command.env("SSHM_ARGUMENTS", arguments.join(" "));
    command
}

/// Traduz o fim do pedido quando a tarefa nem começou.
pub fn refusal(code: Option<i32>, _: &str, _: &AdminTask) -> ServerError {
    match code {
        Some(REFUSED) => ServerError::Cancelled,
        _ => ServerError::Failed("o Windows não abriu o pedido de permissão".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_server_on_another_drive() {
        let path = r#""%SystemRoot%\System32\OpenSSH\sshd.exe""#;
        let found = expand(path, Path::new(r"D:\Windows"));
        assert_eq!(found, r"D:\Windows\System32\OpenSSH\sshd.exe");
        assert_eq!(
            expand(r"E:\ssh\sshd.exe", Path::new("D:")),
            r"E:\ssh\sshd.exe"
        );
    }

    #[test]
    fn reads_firewall_rules() {
        let usual = r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|Profile=Private|LPort=22|App=%SystemRoot%\system32\OpenSSH\sshd.exe|Name=OpenSSH|";
        assert!(rule_opens(usual, 22, "Private"));
        assert!(!rule_opens(usual, 22, "Public"));
        assert!(!rule_opens(usual, 2222, "Private"));
        let ours = "v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|LPort=22|LPort=2222|RA4=LocalSubnet|Name=x|";
        assert!(rule_opens(ours, 2222, "Public"));
        assert!(!rule_opens(&ours.replace("TRUE", "FALSE"), 22, "Public"));
        assert!(!rule_opens(&ours.replace("Allow", "Block"), 22, "Public"));
        // De outro programa, ou que não fala da porta.
        assert!(!rule_opens(&usual.replace("sshd", "node"), 22, "Private"));
        assert!(!rule_opens(
            "v2|Action=Allow|Active=TRUE|Dir=In|",
            22,
            "Private"
        ));
    }

    #[test]
    fn finds_who_signed_in() {
        let text = "P 900 1000\nP 47956 2000\n\
            E 47956 Accepted publickey for ana lima from 192.168.1.5 port 64956 ssh2: ED25519 SHA256:x\n\
            E 33044 Accepted password for bia from 192.168.1.5 port 64956 ssh2\n\
            E 900 Accepted password for caio from fe80::1%12 port 50 ssh2\nlixo";
        let found = read_logins(text);
        let get = |remote: &str| found.get(&remote.parse().ok()?);
        let ana = get("192.168.1.5:64956").map(|l| (l.user.as_str(), l.pid, l.started));
        assert_eq!(ana, Some(("ana lima", 47956, 2000)));
        assert_eq!(get("[fe80::1]:50").map(|l| l.user.as_str()), Some("caio"));
        let sign_in = |remote| get(remote).and_then(|l| l.sign_in.clone());
        assert_eq!(
            sign_in("192.168.1.5:64956"),
            Some(SignIn::Key("SHA256:x".into()))
        );
        assert_eq!(sign_in("[fe80::1]:50"), Some(SignIn::Password));
        // O processo que atendeu a bia já terminou.
        assert_eq!(found.len(), 2);
    }

    /// Um usuário comum não consegue abrir os processos do sistema, como os do servidor.
    #[test]
    fn sees_what_a_system_process_opened() {
        let system = all_processes();
        let services = system.processes().values();
        let pid = services
            .filter(|p| p.name() == "services.exe")
            .map(|p| p.pid().as_u32())
            .next();
        let login = Login {
            user: String::new(),
            pid: pid.unwrap(),
            started: 1,
            sign_in: None,
        };
        let mut known = Known::default();
        known
            .logins
            .insert("127.0.0.1:50".parse().unwrap(), login.clone());
        let seen = opened(&mut known).unwrap();
        let children = seen.iter().filter(|s| s.parent == login.pid);
        assert!(children.filter(|s| s.started > 0).count() > 1);
        assert!(activity(&seen, login.pid, login.started).command);
        // Sem a conexão, nada fica guardado.
        known.logins.clear();
        assert!(opened(&mut known).unwrap().is_empty());
        assert!(known.started.is_empty());
    }

    #[test]
    fn reads_when_each_process_started() {
        let found = read_started("812 700 1000\r\n813 812 2000\nlixo\n814 812\n");
        assert_eq!(
            found,
            HashMap::from([((812, 700), 1000), ((813, 812), 2000)])
        );
    }

    #[test]
    fn never_ends_the_service_itself() {
        let system = processes(ProcessesToUpdate::All);
        let services = system.processes().values().find(|p| {
            let parent = p.parent().and_then(|p| system.process(p));
            parent.is_some_and(|p| p.name() == "services.exe")
        });
        assert!(services.is_some_and(|p| !attends(p, &system, &[])));
        let me = system.process(Pid::from_u32(std::process::id()));
        assert!(me.is_some_and(|p| attends(p, &system, &[])));
    }

    /// Com o servidor do próprio Windows, que é de outra conta. `SSHM_KEY` entra na conta de
    /// administrador que executa o teste, e `SSHM_FILES_KEY` só abre arquivos. A conta comum
    /// `SSHM_COMMON`, com a senha `SSHM_PASSWORD`, só olha.
    #[test]
    #[ignore = "precisa do servidor SSH do Windows e de um administrador"]
    fn tells_and_ends_what_each_person_opened() {
        use std::process::{Child, Stdio};
        use std::time::{Duration, Instant};

        use sshm_application::ports::{Activity, LocalServer};

        use super::super::incoming::end_any;

        let env = |name: &str| std::env::var(name).unwrap();
        let ssh = |key: &str, arguments: &[&str]| -> Child {
            let mut command = Command::new(tool("OpenSSH").join("ssh.exe"));
            command.args(["-F", "none", "-i", &env(key)]);
            command.args(["-o", "StrictHostKeyChecking=no", "-o", "BatchMode=yes"]);
            command.args(arguments);
            command.stdin(Stdio::piped()).stdout(Stdio::piped());
            command.spawn().unwrap()
        };
        let mark = tunnel_mark::Mark::of("SSH-2.0-OpenSSH_for_Windows_9.5").unwrap();
        let of = |change: fn(&mut Activity)| {
            let mut activity = Activity::default();
            change(&mut activity);
            activity
        };
        let server = super::super::SystemServer::new(PathBuf::from("x"));
        let program = std::env::current_exe().unwrap();
        // Como quem está na tela: o Windows esconde o registro do servidor de quem vem pela rede.
        let look = format!(
            "$p = ConvertTo-SecureString $env:SSHM_PASSWORD -AsPlainText -Force; \
             $c = New-Object PSCredential($env:SSHM_COMMON, $p); $f = New-TemporaryFile; \
             Start-Process '{}' 'shows_this_computer --ignored --nocapture' -Credential $c \
             -LoadUserProfile -WorkingDirectory $env:SystemRoot -RedirectStandardOutput $f -Wait; \
             Get-Content $f -Raw -Encoding UTF8",
            program.display()
        );
        for (key, arguments, expected) in [
            (
                "SSHM_KEY",
                vec!["-tt", "localhost"],
                of(|a| a.terminal = true),
            ),
            (
                "SSHM_KEY",
                vec!["localhost", "ping -n 99 127.0.0.1"],
                of(|a| a.command = true),
            ),
            (
                "SSHM_KEY",
                vec!["-s", "localhost", "sftp"],
                of(|a| a.files = true),
            ),
            (
                "SSHM_KEY",
                vec!["localhost", mark.command.as_str()],
                of(|a| a.tunnel = true),
            ),
            ("SSHM_KEY", vec!["-N", "localhost"], Activity::default()),
            // No Windows, `internal-sftp` vira o `sftp-server.exe`.
            (
                "SSHM_FILES_KEY",
                vec!["-s", "localhost", "sftp"],
                of(|a| a.files = true),
            ),
        ] {
            let mut client = ssh(key, &arguments);
            let start = Instant::now();
            let found = loop {
                let found = server.incoming(&[]).unwrap();
                if let [one] = &found[..]
                    && one.activity == Some(expected)
                    && start.elapsed() > Duration::from_secs(2)
                {
                    break one.clone();
                }
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "{key} {arguments:?}: {found:?}"
                );
                std::thread::sleep(Duration::from_millis(300));
            };
            assert!(matches!(found.sign_in, Some(SignIn::Key(_))));

            let seen = run(&mut powershell(&look)).unwrap();
            println!("{key} {arguments:?}, para um usuário comum: {seen}");
            assert!(seen.contains("running: true"));
            assert!(seen.contains(&format!("{:?}, sign_in", found.user)));
            assert!(seen.contains(&format!("{:?}", found.activity)));

            end_any(&[found.id], &[22]).unwrap();
            let code = client.wait().unwrap().code();
            println!("encerrada, com {code:?}");
            if expected.tunnel {
                assert!(mark.was_dismissed(&tunnel_mark::End::Code(code.unwrap().cast_unsigned())));
            }
            assert!(
                server
                    .incoming(&[])
                    .unwrap()
                    .iter()
                    .all(|i| i.id != found.id)
            );
        }
        let system = all_processes();
        let left = system.processes().values();
        assert_eq!(left.filter(|p| p.name() == "findstr.exe").count(), 0);
        assert!(server.status().unwrap().running);
    }

    /// Mostra o que há neste computador, e quanto custa ver.
    #[test]
    #[ignore = "depende do computador"]
    fn shows_this_computer() {
        use sshm_application::ports::LocalServer;
        let server = super::super::SystemServer::new(PathBuf::from("x"));
        let start = std::time::Instant::now();
        println!("{:?} em {:?}", server.status(), start.elapsed());
        println!("{:?} {:?}", server.addresses(), server.incoming(&[]));
        println!("{:?}", run(&mut powershell("throw 'com ação'")));
    }
}
