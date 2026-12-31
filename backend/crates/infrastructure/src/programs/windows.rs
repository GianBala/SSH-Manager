//! Lê do registro os programas que o Windows oferece em "Abrir com".

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use sshm_application::ports::{OpenFileError, Program};
use winreg::RegKey;
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";
const NAME_CACHE: &str = r"Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
/// Programas da Microsoft que o Windows costuma registrar só com o nome do arquivo.
const KNOWN: [(&str, &str); 13] = [
    ("excel", "Excel"),
    ("msaccess", "Access"),
    ("msedge", "Microsoft Edge"),
    ("mspaint", "Paint"),
    ("mspub", "Publisher"),
    ("notepad", "Bloco de Notas"),
    ("olk", "Outlook (novo)"),
    ("onenote", "OneNote"),
    ("outlook", "Outlook"),
    ("powerpnt", "PowerPoint"),
    ("snippingtool", "Ferramenta de Captura"),
    ("winword", "Word"),
    ("wmplayer", "Windows Media Player"),
];
const REGISTERED: &str = r"Software\RegisteredApplications";

pub fn launch(program: &Path, file: &Path) -> io::Result<()> {
    super::spawn(Command::new(program).arg(file))
}

pub fn open_as_text(file: &Path) -> Result<(), OpenFileError> {
    launch(&notepad(), file).map_err(|e| OpenFileError::Other(e.to_string()))
}

fn windows_folder() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from)
}

fn notepad() -> PathBuf {
    windows_folder().join(r"System32\notepad.exe")
}

/// Um programa da loja fica em uma pasta com a versão no nome, que muda a cada atualização. O
/// Windows mantém para ele um atalho que não muda.
fn lasting(path: PathBuf) -> Option<PathBuf> {
    let text = path.to_string_lossy().to_lowercase();
    if !text.contains(r"\windowsapps\") {
        return Some(path);
    }
    let name = path.file_name()?;
    if name.eq_ignore_ascii_case("notepad.exe") {
        return Some(notepad());
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(local.join(r"Microsoft\WindowsApps").join(name))
}

fn classes() -> RegKey {
    RegKey::predef(HKEY_CLASSES_ROOT)
}

/// Programas que declaram abrir alguma das extensões.
pub fn suited(extensions: &[String]) -> Vec<Program> {
    let (classes, user) = (classes(), RegKey::predef(HKEY_CURRENT_USER));
    let mut commands = Vec::new();
    for extension in extensions {
        let mut ids: Vec<String> = Vec::new();
        for (root, path) in [
            (&classes, format!(r".{extension}\OpenWithProgids")),
            (&user, format!(r"{EXPLORER}\.{extension}\OpenWithProgids")),
        ] {
            if let Ok(key) = root.open_subkey(path) {
                ids.extend(key.enum_values().flatten().map(|(id, _)| id));
            }
        }
        let choice = user.open_subkey(format!(r"{EXPLORER}\.{extension}\UserChoice"));
        ids.extend(choice.and_then(|k| k.get_value("ProgId")));
        ids.extend(registered(|types| {
            types.get_value(format!(".{extension}")).ok()
        }));
        commands.extend(ids.iter().filter_map(|id| command_of(&classes, id)));

        let perceived: Option<String> = classes
            .open_subkey(format!(".{extension}"))
            .and_then(|k| k.get_value("PerceivedType"))
            .ok();
        let lists = [
            Some(format!(r".{extension}\OpenWithList")),
            perceived.map(|kind| format!(r"SystemFileAssociations\{kind}\OpenWithList")),
        ];
        for path in lists.into_iter().flatten() {
            if let Ok(list) = classes.open_subkey(path) {
                let names = list.enum_keys().flatten();
                commands.extend(names.filter_map(|name| application(&classes, &name)));
            }
        }
    }
    commands.extend(applications(&classes, |key| {
        key.open_subkey("SupportedTypes").is_ok_and(|types| {
            extensions
                .iter()
                .any(|e| types.get_raw_value(format!(".{e}")).is_ok())
        })
    }));
    named(commands)
}

/// Todos os que aceitam arquivos.
pub fn all() -> Vec<Program> {
    let classes = classes();
    let mut commands = applications(&classes, |_| true);
    let mut ids = registered(|types| {
        let id = types.enum_values().flatten().next()?.0;
        types.get_value(id).ok()
    });
    ids.sort_unstable();
    ids.dedup();
    commands.extend(ids.iter().filter_map(|id| command_of(&classes, id)));
    commands.push(notepad());
    named(commands)
}

/// Consulta os tipos que cada programa registrado declara.
fn registered(pick: impl Fn(&RegKey) -> Option<String>) -> Vec<String> {
    let mut found = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].map(RegKey::predef) {
        let Ok(list) = root.open_subkey(REGISTERED) else {
            continue;
        };
        for (name, _) in list.enum_values().flatten() {
            let types = list
                .get_value::<String, _>(name)
                .and_then(|path| root.open_subkey(format!(r"{path}\FileAssociations")));
            found.extend(types.ok().and_then(|types| pick(&types)));
        }
    }
    found
}

fn applications(classes: &RegKey, wanted: impl Fn(&RegKey) -> bool) -> Vec<PathBuf> {
    let Ok(list) = classes.open_subkey("Applications") else {
        return Vec::new();
    };
    list.enum_keys()
        .flatten()
        .filter(|name| {
            list.open_subkey(name)
                .is_ok_and(|key| key.get_raw_value("NoOpenWith").is_err() && wanted(&key))
        })
        .filter_map(|name| application(classes, &name))
        .collect()
}

fn application(classes: &RegKey, name: &str) -> Option<PathBuf> {
    command_of(classes, &format!(r"Applications\{name}"))
}

fn command_of(classes: &RegKey, id: &str) -> Option<PathBuf> {
    let command: String = ["open", "edit"].iter().find_map(|verb| {
        let key = classes.open_subkey(format!(r"{id}\shell\{verb}\command"));
        key.and_then(|k| k.get_value("")).ok()
    })?;
    executable(&expand(&command))
}

/// Só o caminho do programa. Os argumentos ficam de fora: todos aceitam o arquivo sozinho.
fn executable(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => {
            // Sem aspas, o caminho pode ter espaços; ele acaba no `.exe`.
            let end = command.to_ascii_lowercase().find(".exe")? + 4;
            command.get(..end)?
        }
    };
    path.to_ascii_lowercase()
        .ends_with(".exe")
        .then(|| PathBuf::from(path))
}

/// Troca as variáveis de ambiente, como `%SystemRoot%`. `%1` continua como está.
fn expand(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        result += before;
        let variable = after
            .split_once('%')
            .and_then(|(name, tail)| Some((std::env::var(name).ok()?, tail)));
        rest = match variable {
            Some((value, tail)) => {
                result += &value;
                tail
            }
            None => {
                result.push('%');
                after
            }
        };
    }
    result + rest
}

fn named(paths: Vec<PathBuf>) -> Vec<Program> {
    let system = windows_folder().to_string_lossy().to_lowercase();
    let mut unique: HashMap<String, PathBuf> = HashMap::new();
    for path in paths.into_iter().filter_map(lasting) {
        let key = path.to_string_lossy().to_lowercase();
        // As ferramentas do sistema que servem para abrir arquivos são poucas.
        let tool = key.starts_with(&system) && !key.ends_with(r"\notepad.exe");
        if !tool && path.is_absolute() {
            unique.entry(key).or_insert(path);
        }
    }
    let cache = classes().open_subkey(NAME_CACHE).ok();
    unique
        .into_values()
        // O atalho de um programa da loja existe, mas não é lido como um arquivo comum.
        .filter(|path| path.symlink_metadata().is_ok_and(|m| !m.is_dir()))
        .map(|path| super::program(name_of(&path, cache.as_ref()), path, false))
        .collect()
}

/// O nome que o Windows já mostrou para o programa ou, na falta dele, o do arquivo.
fn name_of(path: &Path, cache: Option<&RegKey>) -> String {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some((_, name)) = KNOWN.iter().find(|(s, _)| stem.eq_ignore_ascii_case(s)) {
        return (*name).to_owned();
    }
    let friendly = |key: &RegKey, value: String| {
        let name: Option<String> = key.get_value(value).ok();
        // `@arquivo,-123` aponta para um texto dentro de outro arquivo.
        name.filter(|n| !n.trim().is_empty() && !n.starts_with('@'))
    };
    cache
        .and_then(|key| friendly(key, format!("{}.FriendlyAppName", path.display())))
        .or_else(|| {
            let key = classes().open_subkey(format!(r"Applications\{file}"));
            friendly(&key.ok()?, "FriendlyAppName".into())
        })
        .unwrap_or_else(|| {
            let mut letters = stem.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string());
            first.unwrap_or_default() + letters.as_str()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_program_out_of_a_command() {
        for (command, expected) in [
            (r#""C:\A b\Code.exe" "%1""#, Some(r"C:\A b\Code.exe")),
            (
                r"C:\Program Files\X\x.EXE /n %1",
                Some(r"C:\Program Files\X\x.EXE"),
            ),
            (r"rundll32.exe shell32.dll,Open %1", Some("rundll32.exe")),
            (r#""C:\x\y.dll" %1"#, None),
            ("", None),
        ] {
            assert_eq!(
                executable(command),
                expected.map(PathBuf::from),
                "{command}"
            );
        }
    }

    #[test]
    fn expands_variables_and_keeps_the_file_marker() {
        let system = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            expand(r#"%SystemRoot%\notepad.exe "%1""#),
            format!(r#"{system}\notepad.exe "%1""#)
        );
        assert_eq!(expand("100% %nao_existe%"), "100% %nao_existe%");
    }

    #[test]
    fn always_offers_the_notepad() {
        let all = all();
        assert!(
            // O registro de alguns computadores tem o nome em maiúsculas.
            all.iter().any(|p| {
                let file = p.path.file_name().unwrap_or_default();
                file.eq_ignore_ascii_case("notepad.exe")
            }),
            "{all:?}"
        );
        // Um caminho com a versão deixaria de valer na próxima atualização do programa.
        for program in &all {
            let path = program.path.to_string_lossy();
            assert!(!path.contains(r"\Program Files\WindowsApps\"), "{path}");
            assert!(program.path.exists() && !program.name.is_empty(), "{path}");
        }
    }
}
