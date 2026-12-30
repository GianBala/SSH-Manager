//! Busca de arquivos e pastas pelo nome.

use crate::pattern::glob;

/// O que o usuário digitou para achar um nome. Com `*` ou `?`, descreve o nome inteiro; sem
/// eles, todas as palavras precisam aparecer. Acentos e maiúsculas não fazem diferença.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameQuery {
    Pattern(String),
    Words(Vec<String>),
}

impl NameQuery {
    /// `None` quando não há o que buscar.
    pub fn new(text: &str) -> Option<Self> {
        let text = plain(text.trim());
        if text.is_empty() {
            None
        } else if text.contains(['*', '?']) {
            Some(Self::Pattern(text))
        } else {
            Some(Self::Words(
                text.split_whitespace().map(str::to_owned).collect(),
            ))
        }
    }

    pub fn matches(&self, name: &str) -> bool {
        let name = plain(name);
        match self {
            Self::Pattern(pattern) => glob(pattern, &name),
            Self::Words(words) => words.iter().all(|word| name.contains(word.as_str())),
        }
    }
}

/// Minúsculas e sem os acentos das línguas de alfabeto latino.
fn plain(text: &str) -> String {
    text.chars()
        // O macOS grava o acento separado da letra.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ś' | 'š' | 'ş' => 's',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_as_people_type() {
        for (query, name, expected) in [
            ("relatorio", "Relatório final.pdf", true),
            ("RELATÓRIO", "relatorio.txt", true),
            ("relatorio", "Relato\u{301}rio.pdf", true),
            ("final rel", "Relatório final.pdf", true),
            ("final 2", "Relatório final.pdf", false),
            ("*.log", "nginx.LOG", true),
            ("*.log", "nginx.log.1", false),
            ("foto ?.png", "foto 2.png", true),
            ("[a]", "x[a].txt", true),
        ] {
            let query = NameQuery::new(query).unwrap();
            assert_eq!(query.matches(name), expected, "{query:?} em {name}");
        }
        assert_eq!(NameQuery::new("  "), None);
    }
}
