//! O arquivo `authorized_keys`: quais chaves podem entrar em um computador.

use thiserror::Error;

/// Começo da linha de uma chave que o aplicativo desativou. Para o servidor, é um comentário.
const INACTIVE: &str = "# SSH Manager, desativada: ";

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

/// Uma chave do arquivo, que pode estar desativada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    pub active: bool,
    pub key: KeyLine<'a>,
}

impl<'a> Entry<'a> {
    /// Outros comentários não contam, mesmo que tenham uma chave.
    pub fn read(line: &'a str) -> Option<Self> {
        let line = line.trim();
        let (active, line) = match line.strip_prefix(INACTIVE) {
            Some(line) => (false, line),
            None => (true, line),
        };
        KeyLine::read(line).map(|key| Self { active, key })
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
        // Como o servidor: a barra vale para a aspa seguinte, mesmo depois de outra barra.
        escaped = c == '\\';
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
    let mut lines = text.lines().filter(|l| Entry::read(l).is_some());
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

fn material(line: &str) -> Option<&str> {
    Entry::read(line).map(|entry| entry.key.material)
}

/// A chave no arquivo: ativa, se estiver em pelo menos uma linha assim, ou desativada.
pub fn find<'a>(text: &'a str, line: &str) -> Option<Entry<'a>> {
    let material = material(line)?;
    let found = || {
        let entries = text.lines().filter_map(Entry::read);
        entries.filter(|e| e.key.material == material)
    };
    found().find(|e| e.active).or_else(|| found().next())
}

/// O arquivo com mais uma chave. `None` se ela já estiver lá, mesmo desativada.
pub fn with_line(text: &str, line: &str) -> Option<String> {
    if material(line).is_none() || find(text, line).is_some() {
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
    let removed = material(line)?;
    let new: String = text
        .split_inclusive('\n')
        .filter(|l| material(l) != Some(removed))
        .collect();
    (new.len() != text.len()).then_some(new)
}

/// O arquivo com outros limites para uma chave, que fica em uma linha só: outra linha dela, com
/// limites diferentes, anularia a mudança. `None` se `line` não estiver mais lá.
pub fn with_options(text: &str, line: &str, options: &str) -> Option<String> {
    let line = line.trim();
    let Entry { active, key } = Entry::read(line)?;
    let mark = if active { "" } else { INACTIVE };
    let space = if options.is_empty() { "" } else { " " };
    let KeyLine {
        algorithm,
        material,
        comment,
        ..
    } = key;
    let new = format!("{mark}{options}{space}{algorithm} {material} {comment}");
    with_single(text, line, new.trim_end())
}

/// O arquivo com a chave desativada em todas as linhas dela, ou ativa em uma só. `None` se ela
/// não estiver lá, ou já estiver assim.
pub fn with_active(text: &str, line: &str, active: bool) -> Option<String> {
    let changed = material(line)?;
    let is_target =
        |l: &str| Entry::read(l).is_some_and(|e| e.key.material == changed && e.active != active);
    if active {
        // A linha pedida, ou a primeira da chave.
        let line = line.trim();
        let mut targets = text.lines().map(str::trim).filter(|l| is_target(l));
        let first = targets.next()?;
        let chosen = if targets.any(|l| l == line) {
            line
        } else {
            first
        };
        return with_single(text, chosen, chosen.strip_prefix(INACTIVE)?);
    }
    let lines = text.split_inclusive('\n').map(|l| {
        if is_target(l) {
            format!("{INACTIVE}{}", l.trim_start())
        } else {
            l.to_owned()
        }
    });
    let new: String = lines.collect();
    (new != text).then_some(new)
}

/// Troca uma linha e tira as outras da mesma chave.
fn with_single(text: &str, old: &str, new: &str) -> Option<String> {
    let replaced = material(old)?;
    let mut found = false;
    let mut result = String::with_capacity(text.len() + new.len());
    for line in text.split_inclusive('\n') {
        if !found && line.trim() == old {
            found = true;
            result.push_str(new);
            // O fim de linha continua o mesmo do arquivo.
            result.push_str(&line[line.trim_end().len()..]);
        } else if material(line) != Some(replaced) {
            result.push_str(line);
        }
    }
    found.then_some(result)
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
    fn a_backslash_before_a_quote_is_read_like_the_server_does() {
        let key = KeyLine::read(r#"command="a \\" b" ssh-rsa AAAA ana"#).unwrap();
        assert_eq!(key.options, Some(r#"command="a \\" b""#));
        assert_eq!(key.comment, "ana");
    }

    #[test]
    fn turns_a_key_off_and_on() {
        let off = with_active(FILE, ANA, false).unwrap();
        assert_eq!(
            off,
            FILE.replace(
                ANA,
                "# SSH Manager, desativada: ssh-ed25519 AAAAana ana@notebook"
            )
        );
        let entry = find(&off, ANA).unwrap();
        assert!(!entry.active);
        assert_eq!(KeyLine::read(off.lines().nth(1).unwrap()), None);
        assert_eq!(with_active(&off, ANA, false), None);
        // Desativada, ela ainda está no arquivo.
        assert_eq!(with_line(&off, ANA), None);
        assert_eq!(with_active(&off, ANA, true).unwrap(), FILE);
        assert_eq!(with_active(FILE, ANA, true), None);
        assert_eq!(without_line(&off, ANA), without_line(FILE, ANA));
        // Um comentário escrito por outra pessoa não vira uma chave desativada.
        assert_eq!(Entry::read("# ssh-ed25519 AAAAana ana"), None);
    }

    #[test]
    fn a_repeated_key_does_not_undo_the_change() {
        let twice = format!("{ANA}\r\n# casa\nno-pty {ANA}\nssh-rsa BBBB bia\n");
        let off = with_active(&twice, ANA, false).unwrap();
        assert!(
            off.lines()
                .filter_map(KeyLine::read)
                .eq(KeyLine::read("ssh-rsa BBBB bia"))
        );
        let second = off.lines().nth(2).unwrap();
        assert_eq!(
            with_active(&off, second, true).unwrap(),
            format!("# casa\nno-pty {ANA}\nssh-rsa BBBB bia\n")
        );
        assert_eq!(
            with_options(&twice, ANA, "restrict,pty").unwrap(),
            format!("restrict,pty {ANA}\r\n# casa\nssh-rsa BBBB bia\n")
        );
    }

    #[test]
    fn changes_the_options_of_the_exact_line() {
        let line = FILE.lines().nth(3).unwrap();
        assert_eq!(
            with_options(FILE, line, "").unwrap(),
            FILE.replace(line, "ssh-rsa BBBB bia da silva")
        );
        // Ela mudou enquanto a janela estava aberta.
        assert_eq!(with_options(FILE, "ssh-rsa BBBB bia", "no-pty"), None);
        let off = with_active(FILE, line, false).unwrap();
        let line = off.lines().nth(3).unwrap();
        let limited = with_options(&off, line, "no-pty").unwrap();
        assert!(
            limited.contains("\n# SSH Manager, desativada: no-pty ssh-rsa BBBB bia da silva\n")
        );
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
