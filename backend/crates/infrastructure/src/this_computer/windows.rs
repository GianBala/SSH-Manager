//! O servidor SSH no Windows: o OpenSSH que vem com o sistema, como recurso opcional.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use sshm_application::ports::{AdminTask, Firewall, Incoming, ProcessId, ServerError};
use sshm_domain::server_config::ServerConfig;
use sysinfo::{Pid, ProcessesToUpdate};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

use super::incoming::{Socket, is_server, processes};
use super::keys_file::KeysFile;
use super::{run, run_checking};

const SERVICE: &str = r"SYSTEM\CurrentControlSet\Services\sshd";
const FIREWALL: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
const AUTOMATIC: u32 = 2;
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

/// O servidor ignora o arquivo se mais alguém puder alterá-lo.
pub fn protect(path: &Path) -> Result<(), String> {
    let icacls = || Command::new(tool("icacls.exe"));
    run(icacls().arg(path).arg("/reset"))?;
    run(icacls().arg(path).args([
        "/inheritance:r",
        "/grant",
        "*S-1-5-18:F",
        "/grant",
        &format!("*{ADMINISTRATORS}:F"),
    ]))
    .map(drop)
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
        _ => Firewall::Partial,
    }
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

pub fn connections(open: &[Socket], known: &mut HashMap<(u32, SocketAddr), u64>) -> Vec<Incoming> {
    let pairs: Vec<(u32, SocketAddr)> = open
        .iter()
        .flat_map(|s| s.pids.iter().map(|pid| (*pid, s.remote)))
        .collect();
    let pids: Vec<_> = pairs.iter().map(|(pid, _)| Pid::from_u32(*pid)).collect();
    let system = processes(ProcessesToUpdate::Some(&pids));
    known.retain(|pair, _| pairs.contains(pair));
    let started = |pid: u32| {
        system
            .process(Pid::from_u32(pid))
            .map_or(0, |p| p.start_time())
    };
    let hidden = |pair: &(u32, SocketAddr)| started(pair.0) == 0 && !known.contains_key(pair);
    if pairs.iter().any(hidden) {
        let times = start_times();
        for pair in &pairs {
            known.insert(*pair, times.get(&pair.0).copied().unwrap_or_default());
        }
    }
    let serves = |pid: u32| system.process(Pid::from_u32(pid)).is_none_or(is_server);
    let found = pairs.iter().filter(|(pid, _)| serves(*pid)).map(|pair| {
        let seen = known.get(pair).copied().unwrap_or_default();
        Incoming {
            id: ProcessId {
                pid: pair.0,
                started: started(pair.0).max(seen),
            },
            address: pair.1.ip().to_string(),
            // O Windows só mostra o dono do processo a um administrador.
            user: None,
        }
    });
    found.collect()
}

/// Início dos processos do servidor, que o Windows não informa pelo caminho comum.
fn start_times() -> HashMap<u32, u64> {
    let script = "Get-CimInstance Win32_Process -Filter \"Name like 'sshd%'\" | ForEach-Object { \
                  \"$($_.ProcessId) $(([DateTimeOffset]$_.CreationDate).ToUnixTimeSeconds())\" }";
    let text = run(&mut powershell(script)).unwrap_or_default();
    let read = |line: &str| {
        let (pid, started) = line.trim().split_once(' ')?;
        Some((pid.parse().ok()?, started.parse().ok()?))
    };
    text.lines().filter_map(read).collect()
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

pub fn force_end(pid: u32) -> Result<(), String> {
    run(Command::new(tool("taskkill.exe")).args(["/F", "/PID", &pid.to_string()])).map(drop)
}

// ---------------------------------------------------- tarefas de administrador

fn join(ports: &[u16]) -> String {
    let ports: Vec<_> = ports.iter().map(u16::to_string).collect();
    ports.join(",")
}

pub fn turn_on(ports: impl Fn() -> Vec<u16>) -> Result<(), ServerError> {
    if machine(SERVICE).is_err() {
        // A regra que vem com o recurso aceita qualquer origem; a nossa, só a rede local.
        let script = "$c = Get-WindowsCapability -Online -Name 'OpenSSH.Server*' | Select-Object -First 1; \
                      if (-not $c) { throw 'o Windows não oferece o recurso OpenSSH Server' }; \
                      try { Add-WindowsCapability -Online -Name $c.Name | Out-Null } catch { \
                      switch -Regex ('{0:x8}' -f $_.Exception.HResult) { \
                      '800f081f|800f0950' { throw 'o Windows não encontrou os arquivos do servidor; instale as atualizações do Windows, reinicie e tente de novo' } \
                      '800f0954|8024002e' { throw 'as configurações deste Windows impedem baixar o servidor; elas costumam ser definidas pela empresa' } \
                      '^8024|^80072e|^80072f' { throw 'o Windows não conseguiu baixar o servidor; confira a internet e tente de novo' } \
                      default { throw } } }; \
                      Get-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue | \
                      Set-NetFirewallRule -RemoteAddress LocalSubnet";
        run(&mut powershell(script)).map_err(ServerError::Install)?;
        if machine(SERVICE).is_err() {
            let reason = "o Windows precisa ser reiniciado para terminar a instalação";
            return Err(ServerError::Install(reason.into()));
        }
    }
    run(&mut powershell(
        "Set-Service sshd -StartupType Automatic; Start-Service sshd",
    ))
    .map_err(ServerError::Failed)?;
    let ports = join(&ports());
    let script = format!(
        "Remove-NetFirewallRule -Name '{RULE}' -ErrorAction SilentlyContinue; \
         New-NetFirewallRule -Name '{RULE}' -DisplayName 'SSH Manager (servidor SSH)' \
         -Direction Inbound -Action Allow -Protocol TCP -LocalPort {ports} \
         -RemoteAddress LocalSubnet -Profile Any | Out-Null"
    );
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
    let path = path
        .trim_matches('"')
        .replace("%SystemRoot%", r"C:\Windows");
    run_checking(Command::new(path).args(arguments))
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
pub fn refusal(code: Option<i32>, _: &AdminTask) -> ServerError {
    match code {
        Some(REFUSED) => ServerError::Cancelled,
        _ => ServerError::Failed("o Windows não abriu o pedido de permissão".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Mostra o que há neste computador, e quanto custa ver.
    #[test]
    #[ignore = "depende do computador"]
    fn shows_this_computer() {
        use sshm_application::ports::LocalServer;
        let server = super::super::SystemServer::new(PathBuf::from("x"));
        let start = std::time::Instant::now();
        println!("{:?} em {:?}", server.status(), start.elapsed());
        println!("{:?} {:?}", server.addresses(), server.incoming());
        println!("{:?}", run(&mut powershell("throw 'com ação'")));
    }
}
