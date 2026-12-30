//! Programas instalados neste computador, e como abrir um arquivo em cada um.

#[cfg(any(unix, test))]
mod desktop_entry;
#[cfg(unix)]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

use std::io;
use std::path::Path;
use std::process::Command;

use sshm_application::ports::{OpenFileError, Program, ProgramList, Programs};

/// Interpretadores e ferramentas que executariam o arquivo em vez de mostrá-lo. Só entram na
/// lista se o usuário os procurar pelo caminho.
const RUNNERS: [&str; 32] = [
    "autohotkey",
    "bash",
    "cmd",
    "conhost",
    "cscript",
    "deno",
    "explorer",
    "java",
    "javaw",
    "mmc",
    "mshta",
    "msiexec",
    "node",
    "openwith",
    "perl",
    "php",
    "powershell",
    "powershell_ise",
    "pwsh",
    "py",
    "python",
    "python3",
    "pythonw",
    "pyw",
    "regedit",
    "ruby",
    "rundll32",
    "sh",
    "wab",
    "winget",
    "wscript",
    "wsl",
];

fn is_runner(program: &Path) -> bool {
    program
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| RUNNERS.contains(&s.to_lowercase().as_str()))
}

pub struct InstalledPrograms;

impl Programs for InstalledPrograms {
    fn list(&self, extensions: &[String]) -> ProgramList {
        let ours = std::env::current_exe().ok();
        let mut suited = system::suited(extensions);
        let mut others = system::all();
        for list in [&mut suited, &mut others] {
            list.retain(|p| !is_runner(&p.path) && Some(&p.path) != ours.as_ref());
            list.sort_by_cached_key(|p| (p.name.to_lowercase(), p.path.clone()));
            list.dedup_by(|a, b| same_path(&a.path, &b.path));
        }
        others.retain(|p| !suited.iter().any(|s| same_path(&s.path, &p.path)));
        ProgramList { suited, others }
    }

    fn open_with(&self, file: &Path, program: &Path) -> Result<(), OpenFileError> {
        if !program.exists() {
            return Err(OpenFileError::ProgramMissing);
        }
        system::launch(program, file)
            .map_err(|e| OpenFileError::Other(format!("{}: {e}", program.display())))
    }

    fn open_by_default(&self, file: &Path) -> Result<(), OpenFileError> {
        open::that_detached(file).map_err(|e| OpenFileError::Other(e.to_string()))
    }

    fn open_as_text(&self, file: &Path) -> Result<(), OpenFileError> {
        system::open_as_text(file)
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

fn spawn(command: &mut Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    // No Unix, um processo que terminou só some depois que alguém recolhe o resultado.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn program(name: String, path: std::path::PathBuf, confined: bool) -> Program {
    Program {
        name,
        path,
        confined,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_run_the_file_is_not_offered() {
        for name in ["PY.EXE", "python.exe", "cmd.exe", "bash"] {
            assert!(is_runner(Path::new(name)), "{name}");
        }
        assert!(!is_runner(Path::new("notepad++.exe")));
        let listed = InstalledPrograms.list(&["py".into(), "txt".into()]);
        for program in listed.suited.iter().chain(&listed.others) {
            assert!(!is_runner(&program.path), "{}", program.path.display());
        }
    }

    #[test]
    fn missing_program_is_told_apart() {
        let missing = Path::new("/nao/existe/editor");
        let error = InstalledPrograms.open_with(Path::new("x"), missing);
        assert!(matches!(error, Err(OpenFileError::ProgramMissing)));
    }

    #[test]
    #[ignore = "mostra o que há neste computador"]
    fn show_installed_programs() {
        for extensions in [
            &["txt", "log", "py"][..],
            &["png", "jpg"],
            &["pdf"],
            &["mp4"],
            &["docx"],
        ] {
            let extensions: Vec<_> = extensions.iter().map(|e| (*e).to_owned()).collect();
            let started = std::time::Instant::now();
            let list = InstalledPrograms.list(&extensions);
            println!("\n{extensions:?} em {:?}", started.elapsed());
            for p in &list.suited {
                println!("  {} | {} | {}", p.name, p.path.display(), p.confined);
            }
            println!(
                "  outros: {:?}",
                list.others.iter().map(|p| &p.name).collect::<Vec<_>>()
            );
        }
    }
}
