//! Cuidados com textos que vêm de fora e viram nomes de arquivo ou endereços.

use crate::files::is_windows_device;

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
    if safe.is_empty() || is_windows_device(safe) {
        format!("_{safe}")
    } else {
        safe.to_owned()
    }
}

/// Texto que um servidor mostra ao usuário, sem o que poderia disfarçá-lo: caracteres de controle,
/// marcas que invertem a ordem da escrita e um tamanho que empurraria o resto para fora da tela.
pub fn server_text(text: &str, max: usize) -> String {
    let hides = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let mut shown = text.chars().filter(|c| !hides(*c));
    let mut kept: String = shown.by_ref().take(max).collect();
    if shown.next().is_some() {
        kept.push('…');
    }
    kept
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
    fn server_texts_cannot_disguise_themselves() {
        assert_eq!(
            server_text("Código:\r\n\x1b[2Jção ", 50),
            "Código:\n[2Jção "
        );
        assert_eq!(server_text("a\u{202e}b\u{2066}c", 50), "abc");
        assert_eq!(server_text("abcdef", 3), "abc…");
        assert_eq!(server_text("abc", 3), "abc");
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
