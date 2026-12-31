//! Shell deste computador em um pseudoterminal.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use sshm_application::ports::{
    LocalShell, LocalShellError, SessionClosed, Shell, ShellEvent, ShellInput, ShellOutput,
};
use sshm_domain::terminal::TerminalSize;
use tokio::sync::{mpsc, oneshot};

const READ_SIZE: usize = 32 * 1024;
/// Blocos lidos e ainda não consumidos. Com a fila cheia, o programa espera, como em um terminal.
const QUEUE: usize = 8;
/// Depois que o shell termina, quanto esperar pelo resto da saída. Um processo deixado em
/// segundo plano pode manter o pseudoterminal aberto para sempre.
const LAST_OUTPUT: Duration = Duration::from_millis(200);

pub struct PtyShell {
    home: PathBuf,
}

impl PtyShell {
    /// O shell começa na pasta `home`.
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }
}

#[cfg(windows)]
fn command() -> CommandBuilder {
    // O PowerShell 7 é opcional; o 5.1 vem com o Windows.
    let modern = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("pwsh.exe"))
            .find(|exe| exe.is_file())
    });
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let program = modern.unwrap_or_else(|| {
        PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
    });
    let mut command = CommandBuilder::new(program);
    command.arg("-NoLogo");
    command
}

#[cfg(unix)]
fn command() -> CommandBuilder {
    CommandBuilder::new(CommandBuilder::new_default_prog().get_shell())
}

fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows(),
        cols: size.cols(),
        ..PtySize::default()
    }
}

fn open(home: PathBuf, size: TerminalSize) -> Result<Shell, LocalShellError> {
    let failed = |e: &dyn std::fmt::Display| LocalShellError(e.to_string());
    let pty = native_pty_system()
        .openpty(pty_size(size))
        .map_err(|e| failed(&e))?;
    let mut command = command();
    command.cwd(home);
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let mut child = pty.slave.spawn_command(command).map_err(|e| failed(&e))?;
    // Só o shell deve segurar o outro lado; senão o fim dele nunca seria percebido.
    drop(pty.slave);
    let killer = child.clone_killer();
    let mut reader = pty.master.try_clone_reader().map_err(|e| failed(&e))?;
    let writer = pty.master.take_writer().map_err(|e| failed(&e))?;

    // A biblioteca só oferece leitura e espera bloqueantes, daí as duas threads.
    let (send, data) = mpsc::channel(QUEUE);
    std::thread::spawn(move || {
        let mut buffer = vec![0; READ_SIZE];
        while let Ok(read @ 1..) = reader.read(&mut buffer) {
            if send.blocking_send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let (exited, exit) = oneshot::channel();
    std::thread::spawn(move || {
        if let Ok(status) = child.wait() {
            let _ = exited.send(status.exit_code());
        }
    });
    Ok(Shell {
        input: Box::new(Input {
            writer: Arc::new(Mutex::new(writer)),
            master: Mutex::new(pty.master),
            killer: Mutex::new(killer),
        }),
        output: Box::new(Output {
            data,
            exit: Some(exit),
        }),
        refused: false,
    })
}

#[async_trait]
impl LocalShell for PtyShell {
    async fn open(&self, size: TerminalSize) -> Result<Shell, LocalShellError> {
        let home = self.home.clone();
        tokio::task::spawn_blocking(move || open(home, size))
            .await
            .map_err(|e| LocalShellError(e.to_string()))?
    }
}

struct Input {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

#[async_trait]
impl ShellInput for Input {
    async fn write(&self, data: Vec<u8>) -> Result<(), SessionClosed> {
        let writer = Arc::clone(&self.writer);
        // Colar um texto grande espera o programa ler.
        tokio::task::spawn_blocking(move || {
            let mut writer = writer.lock().unwrap_or_else(PoisonError::into_inner);
            writer.write_all(&data).and_then(|()| writer.flush())
        })
        .await
        .map_err(|_| SessionClosed)?
        .map_err(|_| SessionClosed)
    }

    async fn resize(&self, size: TerminalSize) -> Result<(), SessionClosed> {
        let master = self.master.lock().unwrap_or_else(PoisonError::into_inner);
        master.resize(pty_size(size)).map_err(|_| SessionClosed)
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let killer = self.killer.get_mut();
        // Falha quando o shell já terminou sozinho.
        let _ = killer.unwrap_or_else(PoisonError::into_inner).kill();
    }
}

struct Output {
    data: mpsc::Receiver<Vec<u8>>,
    /// `None` depois de informar o fim do shell.
    exit: Option<oneshot::Receiver<u32>>,
}

#[async_trait]
impl ShellOutput for Output {
    async fn next(&mut self) -> Option<ShellEvent> {
        let Some(exit) = &mut self.exit else {
            let rest = tokio::time::timeout(LAST_OUTPUT, self.data.recv()).await;
            return rest.ok().flatten().map(ShellEvent::Data);
        };
        tokio::select! {
            biased;
            Some(data) = self.data.recv() => Some(ShellEvent::Data(data)),
            code = exit => {
                self.exit = None;
                code.ok().map(ShellEvent::Exit)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lê até aparecer `text`, respondendo à pergunta de posição do cursor, como faz um terminal.
    async fn wait_for(shell: &mut Shell, text: &str) {
        let mut seen = String::new();
        let reading = async {
            while !seen.contains(text) {
                match shell.output.next().await {
                    Some(ShellEvent::Data(data)) => {
                        let data = String::from_utf8_lossy(&data).into_owned();
                        if data.contains("\x1b[6n") {
                            shell.input.write(b"\x1b[1;1R".to_vec()).await.unwrap();
                        }
                        seen.push_str(&data);
                    }
                    other => panic!("terminou com {other:?} em {seen:?}"),
                }
            }
        };
        let found = tokio::time::timeout(Duration::from_secs(30), reading).await;
        assert!(found.is_ok(), "não apareceu {text:?} em {seen:?}");
    }

    async fn opened() -> Shell {
        let shell = PtyShell::new(std::env::temp_dir());
        shell.open(TerminalSize::new(90, 30)).await.unwrap()
    }

    #[tokio::test]
    async fn runs_commands_and_reports_the_exit_code() {
        let mut shell = opened().await;
        // A soma aparece só na resposta, não no eco do que foi digitado.
        let sum = if cfg!(windows) {
            "echo \"r$(40+2)\"\r"
        } else {
            "echo r$((40+2))\n"
        };
        shell.input.write(sum.into()).await.unwrap();
        wait_for(&mut shell, "r42").await;
        shell
            .input
            .resize(TerminalSize::new(120, 40))
            .await
            .unwrap();
        shell.input.write(b"exit 7\r".to_vec()).await.unwrap();
        let ending = async {
            let mut code = None;
            while let Some(event) = shell.output.next().await {
                if let ShellEvent::Exit(exit) = event {
                    code = Some(exit);
                }
            }
            code
        };
        let code = tokio::time::timeout(Duration::from_secs(30), ending).await;
        assert_eq!(code.unwrap(), Some(7));
    }

    #[tokio::test]
    async fn dropping_the_input_ends_the_shell() {
        let Shell {
            input, mut output, ..
        } = opened().await;
        drop(input);
        let ending = async { while output.next().await.is_some() {} };
        tokio::time::timeout(Duration::from_secs(30), ending)
            .await
            .unwrap();
    }
}
