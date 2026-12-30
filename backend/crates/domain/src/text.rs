//! Cuidados com textos que vêm de fora e viram nomes de arquivo ou endereços.

/// Tira de `name` tudo o que não pode estar em um nome de arquivo no Windows ou no Linux.
pub fn safe_file_name(name: &str) -> String {
    const MAX: usize = 100;
    let safe: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .take(MAX)
        .collect();
    // O Windows ignora pontos e espaços no fim; no começo, o arquivo ficaria oculto no Linux.
    let safe = safe.trim_matches([' ', '.']);
    let stem = safe.split('.').next().unwrap_or_default();
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem))
        || (stem.len() == 4
            && stem.is_char_boundary(3)
            && ["COM", "LPT"]
                .iter()
                .any(|r| r.eq_ignore_ascii_case(&stem[..3]))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if safe.is_empty() || reserved {
        format!("_{safe}")
    } else {
        safe.to_owned()
    }
}

/// Só páginas da web podem ser abertas a partir do terminal: um endereço como `file:` ou de
/// outro programa, escrito por um servidor, poderia executar algo neste computador.
pub fn is_web_link(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    ["https://", "http://"].iter().any(|scheme| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty())
    }) && !link.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe_on_both_systems() {
        for (name, expected) in [
            ("Web produção", "Web produção"),
            ("../../etc/passwd", "-..-etc-passwd"),
            (r"a\b:c*?", "a-b-c--"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("comum", "comum"),
            ("...", "_"),
        ] {
            assert_eq!(safe_file_name(name), expected);
        }
    }

    #[test]
    fn only_web_pages_open() {
        assert!(is_web_link("https://exemplo.com/a?b=c"));
        assert!(is_web_link("HTTP://exemplo.com"));
        for bad in [
            "file:///c:/x.exe",
            "ms-settings:",
            "https://",
            "https://a b",
            "javascript:1",
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }
}
