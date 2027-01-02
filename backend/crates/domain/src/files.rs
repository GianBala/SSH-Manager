//! Arquivos e pastas, deste computador ou de um servidor.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
    /// Dispositivo, socket, ou um link que aponta para o nada.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Em um link, o tipo é o do destino.
    pub kind: EntryKind,
    pub link: bool,
    pub size: u64,
    /// Milissegundos desde 1970.
    pub modified: Option<u64>,
    /// Permissões do Unix, sem o tipo. `None` no Windows.
    pub mode: Option<u32>,
    pub hidden: bool,
}

impl Entry {
    /// Muda quando o conteúdo muda, sem precisar lê-lo.
    pub fn stamp(&self) -> (u64, Option<u64>) {
        (self.size, self.modified)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FileNameError {
    #[error("informe um nome")]
    Empty,
    #[error("o nome não pode ser “{0}”")]
    Reserved(String),
    #[error("o nome não pode ter barra")]
    Separator,
}

/// Confere um nome digitado pelo usuário para algo em um servidor.
pub fn check_name(name: &str) -> Result<(), FileNameError> {
    match name {
        "" => Err(FileNameError::Empty),
        "." | ".." => Err(FileNameError::Reserved(name.to_owned())),
        _ if name.contains(['/', '\0']) => Err(FileNameError::Separator),
        _ => Ok(()),
    }
}

/// Resolve `.`, `..` e barras repetidas de um caminho absoluto do Unix, sem consultar o disco.
pub fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// Junta uma pasta do Unix e o nome de algo dentro dela.
pub fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

/// Pasta que contém `path`, um caminho absoluto do Unix. A raiz não está em nenhuma.
pub fn parent(path: &str) -> Option<String> {
    let path = path.trim_end_matches('/');
    let (folder, _) = path.rsplit_once('/')?;
    Some(if folder.is_empty() { "/" } else { folder }.to_owned())
}

/// Acrescenta um número ao nome, antes da extensão: `notas (2).txt`.
pub fn numbered(name: &str, number: u32) -> String {
    match name.rfind('.') {
        // Em `.bashrc`, o ponto não separa uma extensão.
        Some(dot) if dot > 0 => format!("{} ({number}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({number})"),
    }
}

/// Troca o que o Windows não aceita em um nome de arquivo. O nome pode vir de um servidor
/// mal-intencionado, então isso também impede que ele escape da pasta de destino.
pub fn windows_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // O Windows ignora pontos e espaços no fim.
    let kept = safe.trim_end_matches([' ', '.']);
    let safe = format!("{kept}{}", "_".repeat(safe.len() - kept.len()));
    if is_windows_device(&safe) {
        format!("_{safe}")
    } else {
        safe
    }
}

/// `CON`, `NUL.txt` e afins são dispositivos no Windows, e não arquivos.
pub(crate) fn is_windows_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    // Para o Windows, `COM¹` é o mesmo que `COM1`.
    let is_port = |n: &str| {
        let mut digits = n.chars();
        digits
            .next()
            .is_some_and(|d| d.is_ascii_digit() || matches!(d, '¹' | '²' | '³'))
            && digits.next().is_none()
    };
    matches!(
        upper.as_str(),
        "CON" | "CONIN$" | "CONOUT$" | "PRN" | "AUX" | "NUL"
    ) || ["COM", "LPT"]
        .iter()
        .any(|device| upper.strip_prefix(device).is_some_and(is_port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_folder() {
        assert_eq!(check_name("notas.txt"), Ok(()));
        assert_eq!(check_name(".."), Err(FileNameError::Reserved("..".into())));
        assert_eq!(check_name("a/b"), Err(FileNameError::Separator));
        assert_eq!(check_name(""), Err(FileNameError::Empty));
    }

    #[test]
    fn unix_paths() {
        assert_eq!(normalize("/a//b/./../c/"), "/a/c");
        assert_eq!(normalize("/../.."), "/");
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/a/b", "c"), "/a/b/c");
        assert_eq!(parent("/a/b").as_deref(), Some("/a"));
        assert_eq!(parent("/a").as_deref(), Some("/"));
        assert_eq!(parent("/"), None);
    }

    #[test]
    fn numbers_go_before_the_extension() {
        assert_eq!(numbered("notas.txt", 2), "notas (2).txt");
        assert_eq!(numbered(".bashrc", 2), ".bashrc (2)");
        assert_eq!(numbered("pasta", 3), "pasta (3)");
    }

    #[test]
    fn server_names_are_safe_on_windows() {
        for (name, expected) in [
            ("notas.txt", "notas.txt"),
            (".bashrc", ".bashrc"),
            (r"..\..\inicio", ".._.._inicio"),
            ("12:30?", "12_30_"),
            ("..", "__"),
            ("fim. ", "fim__"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("conin$", "_conin$"),
            ("CONOUT$.txt", "_CONOUT$.txt"),
            ("COM¹", "_COM¹"),
            ("lpt³.log", "_lpt³.log"),
            ("COMO", "COMO"),
            ("COM12", "COM12"),
            ("COM⁴", "COM⁴"),
            ("CONIN", "CONIN"),
        ] {
            assert_eq!(windows_name(name), expected, "{name}");
        }
    }
}
