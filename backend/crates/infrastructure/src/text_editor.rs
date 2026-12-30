//! Abre o editor de texto do computador.

use std::path::{Path, PathBuf};
use std::process::Command;

use sshm_application::ports::TextEditor;

/// Usa sempre um editor de texto, e nunca o programa associado ao tipo do arquivo: abrir assim
/// um `.bat` ou `.desktop` vindo de um servidor executaria o que está nele.
pub struct SystemEditor;

impl TextEditor for SystemEditor {
    fn open(&self, file: &Path, program: Option<&Path>) -> Result<(), String> {
        if let Some(program) = program {
            return launch(&[program.into()], file)
                .map_err(|e| format!("{}: {e}", program.display()));
        }
        let mut last = "nenhum editor de texto encontrado".to_owned();
        for command in defaults() {
            match launch(&command, file) {
                Ok(()) => return Ok(()),
                Err(error) => last = error.to_string(),
            }
        }
        Err(last)
    }
}

fn launch(command: &[PathBuf], file: &Path) -> std::io::Result<()> {
    let (program, arguments) = command
        .split_first()
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut child = Command::new(program).args(arguments).arg(file).spawn()?;
    // No Unix, um processo que terminou só some depois que alguém recolhe o resultado.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(windows)]
fn defaults() -> Vec<Vec<PathBuf>> {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    vec![vec![PathBuf::from(system).join(r"System32\notepad.exe")]]
}

/// O editor escolhido no sistema para textos e, na falta dele, os mais comuns.
#[cfg(unix)]
fn defaults() -> Vec<Vec<PathBuf>> {
    let chosen = Command::new("xdg-mime")
        .args(["query", "default", "text/plain"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let common = ["gnome-text-editor", "gedit", "xed", "kate", "mousepad"];
    chosen
        .map(|name| vec!["gtk-launch".into(), name.into()])
        .into_iter()
        .chain(common.map(|name| vec![name.into()]))
        .collect()
}
