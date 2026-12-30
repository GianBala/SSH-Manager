//! Comandos salvos para repetir em qualquer sessão.

use thiserror::Error;

pub type SnippetId = String;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("preencha o nome e o comando")]
pub struct EmptySnippet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetDraft {
    pub name: String,
    pub command: String,
}

impl SnippetDraft {
    /// Acerta espaços e quebras de linha. O comando não pode levar caracteres de controle: colados
    /// em um terminal, eles valem como teclas e fariam algo que não se vê no texto.
    pub fn cleaned(&self) -> Result<Self, EmptySnippet> {
        let name: String = self
            .name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(255)
            .collect();
        let command: String = self
            .command
            .replace("\r\n", "\n")
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        let command = command.trim_matches('\n').trim_end().to_owned();
        if name.is_empty() || command.trim().is_empty() {
            return Err(EmptySnippet);
        }
        Ok(Self { name, command })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub id: SnippetId,
    pub details: SnippetDraft,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, command: &str) -> SnippetDraft {
        SnippetDraft {
            name: name.into(),
            command: command.into(),
        }
    }

    #[test]
    fn keeps_the_lines_but_not_hidden_keys() {
        let cleaned = draft(" Disco ", "\r\ndf -h\r\n\tdu\u{1b}[A -s\u{3}\n").cleaned();
        assert_eq!(cleaned, Ok(draft("Disco", "df -h\n\tdu[A -s")));
    }

    #[test]
    fn requires_name_and_command() {
        assert_eq!(draft(" ", "ls").cleaned(), Err(EmptySnippet));
        assert_eq!(draft("a", " \n ").cleaned(), Err(EmptySnippet));
    }
}
