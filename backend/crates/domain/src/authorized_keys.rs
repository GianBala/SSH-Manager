//! O arquivo `authorized_keys`: quais chaves podem entrar em um computador.

use thiserror::Error;

/// Uma linha do arquivo que autoriza uma chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyLine<'a> {
    /// Limites da chave, como `from="10.0.0.5"`.
    pub options: Option<&'a str>,
    pub algorithm: &'a str,
    /// A chave em si. É o que identifica a linha.
    pub material: &'a str,
    pub comment: &'a str,
}

impl<'a> KeyLine<'a> {
    /// `None` para comentários e linhas que não são de uma chave.
    pub fn read(line: &'a str) -> Option<Self> {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        let (first, rest) = split_word(line);
        let (options, algorithm, rest) = if is_algorithm(first) {
            (None, first, rest)
        } else {
            let (algorithm, rest) = split_word(rest);
            (Some(first), algorithm, rest)
        };
        let (material, comment) = split_word(rest);
        (is_algorithm(algorithm) && !material.is_empty()).then_some(Self {
            options,
            algorithm,
            material,
            comment,
        })
    }
}

fn is_algorithm(word: &str) -> bool {
    ["ssh-", "ecdsa-sha2-", "sk-ssh-", "sk-ecdsa-"]
        .iter()
        .any(|start| word.starts_with(start))
}

/// Separa a primeira palavra. Dentro de aspas, espaços fazem parte dela.
fn split_word(text: &str) -> (&str, &str) {
    let mut quoted = false;
    let mut escaped = false;
    let end = text.find(|c: char| {
        let quote = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        quoted ^= quote;
        c.is_whitespace() && !quoted
    });
    match end {
        Some(at) => (&text[..at], text[at..].trim_start()),
        None => (text, ""),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PublicLineError {
    #[error("isto não é uma chave pública; ela é uma linha que começa com ssh-ed25519 ou ssh-rsa")]
    NotAKey,
    #[error("essa é a chave privada, que não deve sair do computador dela; use a pública, do .pub")]
    Private,
    #[error("adicione uma chave por vez")]
    Several,
}

/// Confere o que o usuário colou, ou o conteúdo de um `.pub`, e devolve a linha a gravar.
pub fn check_line(text: &str) -> Result<&str, PublicLineError> {
    let text = text.trim();
    if text.contains("PRIVATE KEY") || text.starts_with("PuTTY-User-Key-File-") {
        return Err(PublicLineError::Private);
    }
    let mut lines = text.lines().filter(|l| KeyLine::read(l).is_some());
    let line = lines.next().ok_or(PublicLineError::NotAKey)?;
    if lines.next().is_some() {
        return Err(PublicLineError::Several);
    }
    // Uma linha a mais, mesmo que não seja uma chave, iria junto para o arquivo.
    if text.lines().count() > 1 || line.chars().any(|c| c.is_control() && c != '\t') {
        return Err(PublicLineError::NotAKey);
    }
    Ok(line)
}

/// O arquivo com mais uma chave. `None` se ela já estiver lá.
pub fn with_line(text: &str, line: &str) -> Option<String> {
    let material = KeyLine::read(line)?.material;
    if text
        .lines()
        .filter_map(KeyLine::read)
        .any(|k| k.material == material)
    {
        return None;
    }
    let mut new = text.to_owned();
    if !new.is_empty() && !new.ends_with('\n') {
        new.push('\n');
    }
    new.push_str(line);
    new.push('\n');
    Some(new)
}

/// O arquivo sem uma chave, em todas as linhas em que ela aparece. O resto fica como estava.
/// `None` se ela não estiver lá.
pub fn without_line(text: &str, line: &str) -> Option<String> {
    let material = KeyLine::read(line)?.material;
    let new: String = text
        .split_inclusive('\n')
        .filter(|l| KeyLine::read(l).is_none_or(|k| k.material != material))
        .collect();
    (new.len() != text.len()).then_some(new)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ANA: &str = "ssh-ed25519 AAAAana ana@notebook";
    const FILE: &str = "# do trabalho\r\nssh-ed25519 AAAAana ana@notebook\r\n\r\nfrom=\"10.0.0.5\",command=\"echo \\\"oi ana\\\"\" ssh-rsa BBBB bia da silva\nlinha estranha";

    #[test]
    fn reads_options_and_comments() {
        let keys: Vec<_> = FILE.lines().filter_map(KeyLine::read).collect();
        assert_eq!(keys.len(), 2);
        assert_eq!((keys[0].options, keys[0].comment), (None, "ana@notebook"));
        assert_eq!(keys[1].material, "BBBB");
        assert_eq!(keys[1].comment, "bia da silva");
        assert!(keys[1].options.unwrap().ends_with("\\\"oi ana\\\"\""));
        assert_eq!(KeyLine::read("#ssh-rsa AAAA"), None);
        assert_eq!(KeyLine::read("ssh-rsa"), None);
    }

    #[test]
    fn changes_only_the_line_of_the_key() {
        let without = without_line(FILE, ANA).unwrap();
        assert_eq!(
            without,
            FILE.replace("ssh-ed25519 AAAAana ana@notebook\r\n", "")
        );
        assert_eq!(without_line(&without, ANA), None);
        // O comentário pode ser outro: vale a chave.
        assert_eq!(with_line(FILE, "ssh-ed25519 AAAAana outro"), None);
        assert_eq!(
            with_line(&without, ANA).unwrap(),
            format!("{without}\n{ANA}\n")
        );
        assert_eq!(with_line("", ANA).unwrap(), format!("{ANA}\n"));
    }

    #[test]
    fn accepts_only_one_public_key() {
        assert_eq!(check_line(&format!("\n {ANA}\r\n")), Ok(ANA));
        let private = "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END";
        assert_eq!(check_line(private), Err(PublicLineError::Private));
        assert_eq!(check_line("oi"), Err(PublicLineError::NotAKey));
        assert_eq!(
            check_line(&format!("{ANA}\nssh-rsa BBBB")),
            Err(PublicLineError::Several)
        );
        assert_eq!(
            check_line(&format!("{ANA}\noutra coisa")),
            Err(PublicLineError::NotAKey)
        );
    }
}
