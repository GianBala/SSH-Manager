//! Pede a permissão de administrador ao sistema e executa uma tarefa com ela.
//!
//! O aplicativo nunca roda inteiro como administrador. Ele abre outra cópia de si mesmo, que só
//! sabe fazer as tarefas de [`AdminTask`], conversa com ela por uma conexão interna do computador
//! e termina. O segredo garante a cada lado que o outro é quem ele espera.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Child, Stdio};
use std::time::Duration;

use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use sshm_application::ports::{
    AdminTask, Administrator, AuthorizedKey, Firewall, Inspection, ProcessId, ServerError,
};

use super::keys_file::describe;
use super::tasks::Requester;
use super::{config, system, tasks, user};

/// Com este argumento, o programa só atende um pedido de administrador.
const SERVE: &str = "--administrar";
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Nenhum pedido ou resposta chega perto disto.
const MAX_MESSAGE: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Request {
    task: Task,
    requester: Requester,
}

#[derive(Serialize, Deserialize)]
enum Task {
    Inspect,
    TurnOn,
    TurnOff,
    AllowPublic(bool),
    SetPasswords(bool),
    Authorize(String),
    Revoke(String),
    SetLimits {
        line: String,
        options: String,
    },
    SetActive {
        line: String,
        active: bool,
    },
    /// O número e o início de cada processo.
    End(Vec<(u32, u64)>),
}

impl From<AdminTask> for Task {
    fn from(task: AdminTask) -> Self {
        match task {
            AdminTask::Inspect => Self::Inspect,
            AdminTask::TurnOn => Self::TurnOn,
            AdminTask::TurnOff => Self::TurnOff,
            AdminTask::AllowPublic(allowed) => Self::AllowPublic(allowed),
            AdminTask::SetPasswords(allowed) => Self::SetPasswords(allowed),
            AdminTask::Authorize(line) => Self::Authorize(line),
            AdminTask::Revoke(line) => Self::Revoke(line),
            AdminTask::SetLimits { line, options } => Self::SetLimits { line, options },
            AdminTask::SetActive { line, active } => Self::SetActive { line, active },
            AdminTask::End(ids) => Self::End(ids.iter().map(|i| (i.pid, i.started)).collect()),
        }
    }
}

impl From<Task> for AdminTask {
    fn from(task: Task) -> Self {
        match task {
            Task::Inspect => Self::Inspect,
            Task::TurnOn => Self::TurnOn,
            Task::TurnOff => Self::TurnOff,
            Task::AllowPublic(allowed) => Self::AllowPublic(allowed),
            Task::SetPasswords(allowed) => Self::SetPasswords(allowed),
            Task::Authorize(line) => Self::Authorize(line),
            Task::Revoke(line) => Self::Revoke(line),
            Task::SetLimits { line, options } => Self::SetLimits { line, options },
            Task::SetActive { line, active } => Self::SetActive { line, active },
            Task::End(ids) => Self::End(
                ids.into_iter()
                    .map(|(pid, started)| ProcessId { pid, started })
                    .collect(),
            ),
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Done {
        ports: Vec<u16>,
        firewall: String,
        passwords: Option<bool>,
        password_exceptions: Option<bool>,
        /// As linhas do arquivo.
        keys: Option<Vec<String>>,
    },
    Gone,
    NoKey,
    NotAKey,
    KeyExists,
    KeyInactive,
    KeyChanged,
    Keys(String),
    Install(String),
    Config(String),
    Failed(String),
}

const FIREWALLS: [(&str, Firewall); 6] = [
    ("private", Firewall::Private),
    ("open", Firewall::Open),
    ("partial", Firewall::Partial),
    ("closed", Firewall::Closed),
    ("off", Firewall::Off),
    ("unknown", Firewall::Unknown),
];

impl From<Result<Inspection, ServerError>> for Reply {
    fn from(result: Result<Inspection, ServerError>) -> Self {
        match result {
            Ok(done) => {
                let name = FIREWALLS.iter().find(|(_, f)| *f == done.firewall);
                let lines = |keys: Vec<AuthorizedKey>| keys.into_iter().map(|k| k.line).collect();
                Self::Done {
                    ports: done.ports,
                    firewall: name.map_or("unknown", |(n, _)| n).to_owned(),
                    passwords: done.passwords,
                    password_exceptions: done.password_exceptions,
                    keys: done.keys.map(lines),
                }
            }
            Err(ServerError::Gone) => Self::Gone,
            Err(ServerError::NoKey) => Self::NoKey,
            Err(ServerError::NotAKey) => Self::NotAKey,
            Err(ServerError::KeyExists) => Self::KeyExists,
            Err(ServerError::KeyInactive) => Self::KeyInactive,
            Err(ServerError::KeyChanged) => Self::KeyChanged,
            Err(ServerError::Keys(m)) => Self::Keys(m),
            Err(ServerError::Install(m)) => Self::Install(m),
            Err(ServerError::Config(m)) => Self::Config(m),
            Err(ServerError::Failed(m)) => Self::Failed(m),
            Err(other) => Self::Failed(other.to_string()),
        }
    }
}

impl From<Reply> for Result<Inspection, ServerError> {
    fn from(reply: Reply) -> Self {
        Err(match reply {
            Reply::Done {
                ports,
                firewall,
                passwords,
                password_exceptions,
                keys,
            } => {
                let found = FIREWALLS.iter().find(|(name, _)| *name == firewall);
                return Ok(Inspection {
                    ports,
                    firewall: found.map_or(Firewall::Unknown, |(_, f)| *f),
                    passwords,
                    password_exceptions,
                    keys: keys.map(|lines| lines.iter().filter_map(|l| describe(l)).collect()),
                });
            }
            Reply::Gone => ServerError::Gone,
            Reply::NoKey => ServerError::NoKey,
            Reply::NotAKey => ServerError::NotAKey,
            Reply::KeyExists => ServerError::KeyExists,
            Reply::KeyInactive => ServerError::KeyInactive,
            Reply::KeyChanged => ServerError::KeyChanged,
            Reply::Keys(m) => ServerError::Keys(m),
            Reply::Install(m) => ServerError::Install(m),
            Reply::Config(m) => ServerError::Config(m),
            Reply::Failed(m) => ServerError::Failed(m),
        })
    }
}

fn send(stream: &mut TcpStream, message: &impl Serialize) -> io::Result<()> {
    let mut text = serde_json::to_vec(message)?;
    text.push(b'\n');
    stream.write_all(&text)
}

fn receive(stream: &TcpStream) -> io::Result<String> {
    let mut line = String::new();
    io::Read::take(BufReader::new(stream.try_clone()?), MAX_MESSAGE).read_line(&mut line)?;
    if line.ends_with('\n') {
        Ok(line.trim_end().to_owned())
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

// ------------------------------------------------------------------ quem pede

/// Um pedido por vez: cada um abre uma janela de permissão.
#[derive(Default)]
pub struct Elevation {
    turn: std::sync::Mutex<()>,
}

impl Administrator for Elevation {
    fn perform(&self, task: AdminTask) -> Result<Inspection, ServerError> {
        let _turn = self
            .turn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let requester = Requester {
            account: user(),
            keys_protected: system::protected_keys(&config::read()).is_some(),
        };
        if system::is_administrator() {
            return tasks::perform(&task, &requester);
        }
        let failed = |e: io::Error| ServerError::Failed(e.to_string());
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|e| ServerError::Failed(e.to_string()))?;
        let secret = HEXLOWER.encode(&secret);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let program = std::env::current_exe().map_err(failed)?;
        let mut arguments = vec![SERVE.to_owned(), port.to_string()];
        // Qualquer programa vê os argumentos dos outros, então o segredo vai pela entrada. O pedido de
        // permissão do Windows não a repassa, e lá só os programas do próprio usuário os veem.
        if cfg!(windows) {
            arguments.push(secret.clone());
        }
        let mut command = system::as_administrator(&program, &arguments);
        command
            .stdin(if cfg!(windows) {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::null())
            // No Linux, é o que diz por que a permissão não veio.
            .stderr(if cfg!(unix) {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut child = command
            .spawn()
            .map_err(|_| system::refusal(None, "", &task))?;
        if let Some(mut input) = child.stdin.take() {
            // Se o pedido já terminou, quem espera por ele logo abaixo descobre o motivo.
            let _ = input.write_all(format!("{secret}\n").as_bytes());
        }
        let Some(mut stream) = wait_for(&listener, &secret, &mut child).map_err(failed)? else {
            let code = child.wait().ok().and_then(|s| s.code());
            let mut reason = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = stderr.read_to_string(&mut reason);
            }
            return Err(system::refusal(code, &reason, &task));
        };
        // O que a tarefa escrever não interessa, mas não pode encher o canal e travá-la.
        if let Some(mut stderr) = child.stderr.take() {
            std::thread::spawn(move || io::copy(&mut stderr, &mut io::sink()));
        }
        let request = Request {
            task: task.into(),
            requester,
        };
        // Instalar o servidor leva minutos, então a resposta não tem prazo. Se o outro processo
        // terminar antes, a conexão se fecha.
        let answer = send(&mut stream, &request)
            .and_then(|()| stream.set_read_timeout(None))
            .and_then(|()| receive(&stream))
            .and_then(|text| Ok(serde_json::from_str::<Reply>(&text)?));
        let _ = child.wait();
        answer.map_err(failed)?.into()
    }
}

/// Espera a cópia com permissão se apresentar. `None` se ela não chegou a abrir.
fn wait_for(
    listener: &TcpListener,
    secret: &str,
    child: &mut Child,
) -> io::Result<Option<TcpStream>> {
    listener.set_nonblocking(true)?;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                stream.set_read_timeout(Some(HELLO_TIMEOUT))?;
                if receive(&stream).is_ok_and(|hello| hello == secret) {
                    return Ok(Some(stream));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if child.try_wait()?.is_some() {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => return Err(e),
        }
    }
}

// ---------------------------------------------------------------- quem atende

/// Atende o pedido de outra cópia do programa, se esta foi aberta para isso.
pub fn serves() -> bool {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some((port, secret)) = invitation(&arguments) else {
        return false;
    };
    let secret = secret.map_or_else(|| read_secret(io::stdin().lock()), Ok);
    if let Ok(port) = port.parse()
        && let Err(error) = secret.and_then(|secret| serve(port, &secret))
    {
        eprintln!("pedido de administrador: {error}");
    }
    true
}

/// A porta de quem pede e, só no Windows, o segredo.
fn invitation(arguments: &[String]) -> Option<(&str, Option<String>)> {
    match arguments {
        [first, port, secret] if first == SERVE && cfg!(windows) => {
            Some((port, Some(secret.clone())))
        }
        [first, port] if first == SERVE && cfg!(not(windows)) => Some((port, None)),
        _ => None,
    }
}

fn read_secret(input: impl BufRead) -> io::Result<String> {
    const MAX_SECRET: u64 = 256;
    let mut line = String::new();
    io::Read::take(input, MAX_SECRET).read_line(&mut line)?;
    Ok(line.trim_end().to_owned())
}

fn serve(port: u16, secret: &str) -> io::Result<()> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.write_all(format!("{secret}\n").as_bytes())?;
    stream.set_read_timeout(Some(HELLO_TIMEOUT))?;
    let request: Request = serde_json::from_str(&receive(&stream)?)?;
    let result = tasks::perform(&request.task.into(), &request.requester);
    send(&mut stream, &Reply::from(result))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const KEY: &str = "# SSH Manager, desativada: no-port-forwarding ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ ana";

    #[test]
    fn messages_survive_the_trip() {
        let done = Inspection {
            ports: vec![22, 2200],
            firewall: Firewall::Partial,
            passwords: Some(false),
            password_exceptions: Some(true),
            keys: Some(vec![describe(KEY).unwrap()]),
        };
        let only_private = Inspection {
            firewall: Firewall::Private,
            ..done.clone()
        };
        for result in [
            Ok(done),
            Ok(only_private),
            Err(ServerError::Config("linha 3".into())),
            Err(ServerError::KeyInactive),
        ] {
            let text = serde_json::to_string(&Reply::from(result.clone())).unwrap();
            let back: Result<_, _> = serde_json::from_str::<Reply>(&text).unwrap().into();
            assert_eq!(back, result);
        }
        let line = KEY.to_owned();
        for task in [
            AdminTask::End(vec![ProcessId { pid: 7, started: 9 }]),
            AdminTask::SetActive { line, active: true },
            AdminTask::AllowPublic(true),
        ] {
            let text = serde_json::to_string(&Task::from(task.clone())).unwrap();
            let back = serde_json::from_str::<Task>(&text).unwrap();
            assert_eq!(AdminTask::from(back), task);
        }
    }

    #[test]
    fn the_secret_only_travels_in_arguments_on_windows() {
        let read = |arguments: &[&str]| {
            let arguments: Vec<String> = arguments.iter().map(|a| (*a).to_owned()).collect();
            invitation(&arguments).map(|(port, secret)| (port.to_owned(), secret))
        };
        let (with, without) = (read(&[SERVE, "80", "s"]), read(&[SERVE, "80"]));
        if cfg!(windows) {
            assert_eq!(
                (with, without),
                (Some(("80".into(), Some("s".into()))), None)
            );
        } else {
            assert_eq!((with, without), (None, Some(("80".into(), None))));
        }
        assert_eq!(read(&["arquivo", "80", "s"]), None);
        assert_eq!(read_secret(&b"abc\nresto"[..]).unwrap(), "abc");
        assert_eq!(read_secret(&[b'x'; 1000][..]).unwrap().len(), 256);
    }

    #[test]
    fn only_who_knows_the_secret_is_heard() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut child = if cfg!(windows) {
            std::process::Command::new("ping")
                .args(["-n", "20", "127.0.0.1"])
                .stdout(Stdio::null())
                .spawn()
        } else {
            std::process::Command::new("sleep").arg("20").spawn()
        }
        .unwrap();
        let visitors = std::thread::spawn(move || {
            for hello in ["errado\n", "certo\n"] {
                let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
                stream.write_all(hello.as_bytes()).unwrap();
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        assert!(wait_for(&listener, "certo", &mut child).unwrap().is_some());
        visitors.join().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(wait_for(&listener, "certo", &mut child).unwrap().is_none());
    }
}
