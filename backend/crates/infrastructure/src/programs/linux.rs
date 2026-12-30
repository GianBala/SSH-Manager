//! Lê os programas dos arquivos `.desktop` do sistema, do usuário, do Flatpak e do Snap.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use sshm_application::ports::{OpenFileError, Program};

use super::desktop_entry::{DesktopEntry, parse};

const SNAP: &str = "/var/lib/snapd/desktop";
const TEXT: &str = "text/plain";

/// Pastas de dados, da que mais vale para a que menos vale.
fn data_folders() -> Vec<PathBuf> {
    let variable = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let own = variable("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".local/share")));
    let shared = variable("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut folders: Vec<PathBuf> = own.clone().into_iter().collect();
    folders.extend(std::env::split_paths(&shared));
    // Podem faltar na variável, se o aplicativo não foi aberto pela área de trabalho.
    folders.extend(own.map(|o| o.join("flatpak/exports/share")));
    folders.extend(["/var/lib/flatpak/exports/share", SNAP, "/usr/share"].map(PathBuf::from));
    let mut seen = HashSet::new();
    folders.retain(|f| seen.insert(f.clone()));
    folders
}

fn languages() -> Vec<String> {
    let chosen = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let full = chosen.split(['.', '@']).next().unwrap_or_default();
    let short = full.split('_').next().unwrap_or_default();
    vec![full.to_owned(), short.to_owned()]
}

fn read(path: &Path) -> Option<DesktopEntry> {
    parse(&std::fs::read_to_string(path).ok()?, &languages())
}

/// Atalhos de cada programa. O do usuário vale no lugar do que o sistema traz com o mesmo nome,
/// inclusive para escondê-lo.
fn entries() -> Vec<(PathBuf, DesktopEntry)> {
    let mut found: HashMap<PathBuf, Option<(PathBuf, DesktopEntry)>> = HashMap::new();
    for data in data_folders() {
        let root = data.join("applications");
        let mut waiting = vec![root.clone()];
        while let Some(folder) = waiting.pop() {
            for item in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = item.path();
                if item.file_type().is_ok_and(|t| t.is_dir()) {
                    waiting.push(path);
                } else if path.extension().is_some_and(|e| e == "desktop")
                    && let Ok(id) = path.strip_prefix(&root)
                {
                    found
                        .entry(id.to_owned())
                        .or_insert_with(|| read(&path).map(|entry| (path, entry)));
                }
            }
        }
    }
    found
        .into_values()
        .flatten()
        .filter(|(_, e)| !e.hidden && !e.terminal && is_installed(e))
        .collect()
}

fn is_installed(entry: &DesktopEntry) -> bool {
    let program = entry.program();
    let runs_file = program
        .as_deref()
        .is_some_and(|p| super::is_runner(Path::new(p)));
    let exists = |name: &str| {
        let path = Path::new(name);
        if path.is_absolute() {
            return path.exists();
        }
        let folders = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&folders).any(|f| f.join(name).exists())
    };
    !runs_file && entry.needs.iter().chain(&program).all(|name| exists(name))
}

fn programs(wanted: impl Fn(&DesktopEntry) -> bool) -> Vec<Program> {
    entries()
        .into_iter()
        .filter(|(_, entry)| wanted(entry))
        .map(|(path, entry)| {
            // Um Snap não enxerga as pastas ocultas da pasta pessoal, onde ficam as cópias.
            let confined = path.starts_with(SNAP);
            super::program(entry.name, path, confined)
        })
        .collect()
}

/// Programas que declaram abrir alguma das extensões.
pub fn suited(extensions: &[String]) -> Vec<Program> {
    let types = types_of(extensions);
    programs(|entry| entry.types.iter().any(|t| types.contains(t)))
}

/// Todos os que aceitam arquivos.
pub fn all() -> Vec<Program> {
    programs(DesktopEntry::takes_files)
}

/// Tipos MIME das extensões e os mais gerais que os contêm: quem abre `text/plain` abre um
/// código em Python.
fn types_of(extensions: &[String]) -> HashSet<String> {
    let folders = data_folders();
    let read = |name: &str| -> Vec<String> {
        let texts = folders.iter().map(|f| f.join("mime").join(name));
        texts
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .collect()
    };
    let mut types: HashSet<String> = HashSet::new();
    // Cada linha é `peso:tipo:padrão`.
    for line in read("globs2").iter().flat_map(|t| t.lines()) {
        let mut fields = line.split(':').skip(1);
        if let (Some(kind), Some(pattern)) = (fields.next(), fields.next())
            && let Some(extension) = pattern.strip_prefix("*.")
            && extensions.iter().any(|e| e.eq_ignore_ascii_case(extension))
        {
            types.insert(kind.to_owned());
        }
    }
    let parents = read("subclasses");
    let pairs: Vec<_> = parents
        .iter()
        .flat_map(|t| t.lines())
        .filter_map(|line| line.split_once(' '))
        .collect();
    loop {
        let more: Vec<_> = pairs
            .iter()
            .filter(|(kind, parent)| types.contains(*kind) && !types.contains(*parent))
            .map(|(_, parent)| (*parent).to_owned())
            .collect();
        if more.is_empty() {
            break;
        }
        types.extend(more);
    }
    if types.is_empty() || types.iter().any(|t| t.starts_with("text/")) {
        types.insert(TEXT.to_owned());
    }
    // Contém quase tudo, e não diz nada sobre o arquivo.
    types.remove("application/octet-stream");
    types
}

/// `program` é um atalho `.desktop` ou o próprio executável.
pub fn launch(program: &Path, file: &Path) -> io::Result<()> {
    if program.extension().is_none_or(|e| e != "desktop") {
        return super::spawn(Command::new(program).arg(file));
    }
    let entry = read(program).ok_or(io::ErrorKind::InvalidData)?;
    let command = entry.command(file, program);
    let (name, arguments) = command.split_first().ok_or(io::ErrorKind::InvalidData)?;
    super::spawn(Command::new(name).args(arguments))
}

/// O editor escolhido no sistema para textos e, na falta dele, os mais comuns.
pub fn open_as_text(file: &Path) -> Result<(), OpenFileError> {
    let chosen = Command::new("xdg-mime")
        .args(["query", "default", TEXT])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let chosen = chosen.and_then(|name| {
        let mut places = data_folders().into_iter();
        places.find_map(|f| Some(f.join("applications").join(&name)).filter(|p| p.exists()))
    });
    let common = ["gnome-text-editor", "gedit", "xed", "kate", "mousepad"];
    let named = chosen.into_iter().chain(common.map(PathBuf::from));
    // A lista exige ler todos os atalhos, então fica para quando os outros faltam.
    let detected = std::iter::once_with(|| suited(&["txt".to_owned()]))
        .flatten()
        .map(|program| program.path);
    let mut problem = "nenhum editor de texto encontrado".to_owned();
    for program in named.chain(detected) {
        match launch(&program, file) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => problem = error.to_string(),
        }
    }
    Err(OpenFileError::Other(problem))
}
