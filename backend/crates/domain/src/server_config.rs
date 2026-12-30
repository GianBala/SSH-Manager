//! O que interessa do `sshd_config`, a configuração do servidor SSH.

use crate::external::SSH_PORT;
use crate::ssh_config::split_option;

const MAX_INCLUDE_DEPTH: usize = 16;

/// Marcas do trecho que o aplicativo acrescenta, para depois tirar só ele.
const START: &str = "# SSH Manager: início";
const END: &str = "# SSH Manager: fim";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerConfig {
    ports: Vec<u16>,
    password: Option<bool>,
    keyboard: Option<bool>,
    /// Havia um arquivo que não pôde ser lido antes de a resposta aparecer.
    doubtful: bool,
    key_files: Option<String>,
    /// As contas de administrador do Windows usam um arquivo de chaves só delas.
    pub admin_keys: bool,
}

impl ServerConfig {
    /// A configuração que o Windows cria quando o servidor liga pela primeira vez.
    pub fn windows_default() -> Self {
        Self {
            admin_keys: true,
            ..Self::default()
        }
    }

    /// `included` devolve o conteúdo dos arquivos de um `Include`, ou `None` para os que não puderam
    /// ser lidos.
    pub fn read(text: &str, included: &dyn Fn(&str) -> Vec<Option<String>>) -> Self {
        let mut config = Self::default();
        config.add(text, false, 0, included);
        config
    }

    /// Vale o primeiro valor de cada opção. O que está em um `Match` só vale para alguns casos.
    fn add(
        &mut self,
        text: &str,
        mut conditional: bool,
        depth: usize,
        included: &dyn Fn(&str) -> Vec<Option<String>>,
    ) {
        for (key, value) in text.lines().filter_map(split_option) {
            match key.as_str() {
                "match" => conditional = !value.trim().eq_ignore_ascii_case("all"),
                "include" if depth < MAX_INCLUDE_DEPTH => {
                    for file in included(&value) {
                        match file {
                            Some(text) => self.add(&text, conditional, depth + 1, included),
                            None => self.doubtful |= self.password.is_none(),
                        }
                    }
                }
                "authorizedkeysfile" if value.contains("administrators_authorized_keys") => {
                    self.admin_keys = true;
                }
                _ if conditional => {}
                "port" => self.ports.extend(value.trim().parse::<u16>().ok()),
                "passwordauthentication" => {
                    self.password.get_or_insert(is_yes(&value));
                }
                "kbdinteractiveauthentication" | "challengeresponseauthentication" => {
                    self.keyboard.get_or_insert(is_yes(&value));
                }
                "authorizedkeysfile" => {
                    self.key_files.get_or_insert(value);
                }
                _ => {}
            }
        }
    }

    pub fn ports(&self) -> Vec<u16> {
        if self.ports.is_empty() {
            vec![SSH_PORT]
        } else {
            self.ports.clone()
        }
    }

    /// Se alguém pode entrar com senha. `None` se não dá para saber.
    ///
    /// No Linux, a senha também pode ser pedida pelo modo interativo (`keyboard`).
    pub fn allows_passwords(&self, keyboard: bool) -> Option<bool> {
        if self.doubtful {
            return None;
        }
        let interactive = keyboard && self.keyboard.unwrap_or(true);
        Some(self.password.unwrap_or(true) || interactive)
    }

    /// O arquivo de onde o servidor lê as chaves, se não for o de costume.
    pub fn unusual_key_file(&self) -> Option<&str> {
        let files = self.key_files.as_deref()?;
        let usual = [".ssh/authorized_keys", "%h/.ssh/authorized_keys"];
        let found = files.split_whitespace().any(|f| usual.contains(&f));
        (!found).then_some(files)
    }
}

fn is_yes(value: &str) -> bool {
    !value.trim().eq_ignore_ascii_case("no")
}

/// Lê a resposta de `sshd -T`, que mostra a configuração em vigor.
pub fn effective_passwords(output: &str) -> Option<bool> {
    let value = |name: &str| {
        output.lines().find_map(|line| {
            let (key, value) = line.split_once(' ')?;
            key.eq_ignore_ascii_case(name).then(|| is_yes(value))
        })
    };
    let password = value("passwordauthentication")?;
    let keyboard = value("kbdinteractiveauthentication").unwrap_or(false);
    Some(password || (keyboard && !cfg!(windows)))
}

/// Opções que permitem ou bloqueiam a entrada por senha.
pub fn password_options(allowed: bool) -> &'static str {
    if allowed {
        "PasswordAuthentication yes\n"
    } else {
        "PasswordAuthentication no\nKbdInteractiveAuthentication no\n"
    }
}

/// A configuração com as opções no começo, onde valem mais que as demais. O trecho anterior do
/// aplicativo, se houver, sai. Sem opções, só tira o trecho.
pub fn with_block(text: &str, options: Option<&str>) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines = || text.lines().map(str::trim);
    // Sem a marca do fim, apagada à mão, não dá para saber até onde o trecho ia.
    let complete = lines().skip_while(|l| *l != START).any(|l| l == END);
    let mut inside = false;
    let rest = text.split_inclusive('\n').filter(|line| {
        let line = line.trim();
        let starts = complete && line == START;
        inside |= starts;
        let keep = !inside;
        inside &= line != END;
        keep
    });
    let block = options.map(|o| format!("{START}\n{o}{END}\n").replace('\n', newline));
    block.into_iter().chain(rest.map(str::to_owned)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> ServerConfig {
        ServerConfig::read(text, &|pattern| match pattern {
            "ours" => vec![Some(
                "PasswordAuthentication no\nKbdInteractiveAuthentication no".into(),
            )],
            "secret" => vec![None],
            "match" => vec![Some("Match User ana\nPort 9".into())],
            _ => vec![],
        })
    }

    #[test]
    fn the_first_value_wins() {
        let config = read("Port 2222\nPort 22\nInclude ours\nPasswordAuthentication yes");
        assert_eq!(config.ports(), [2222, 22]);
        assert_eq!(config.allows_passwords(true), Some(false));
        assert_eq!(read("").allows_passwords(false), Some(true));
        assert_eq!(read("").ports(), [22]);
        let half = read("PasswordAuthentication no");
        assert_eq!(half.allows_passwords(true), Some(true));
        assert_eq!(half.allows_passwords(false), Some(false));
    }

    #[test]
    fn what_cannot_be_read_leaves_a_doubt() {
        let after = read("Include secret\nPasswordAuthentication no");
        assert_eq!(after.allows_passwords(true), None);
        let before = read("Include ours\nInclude secret");
        assert_eq!(before.allows_passwords(true), Some(false));
    }

    #[test]
    fn conditions_do_not_count() {
        let text = "Include match\nPort 2200\nMatch Group administrators\nAuthorizedKeysFile __PROGRAMDATA__/ssh/administrators_authorized_keys\nPasswordAuthentication no";
        let config = read(text);
        assert_eq!(config.ports(), [2200]);
        assert!(config.admin_keys);
        assert_eq!(config.allows_passwords(false), Some(true));
        assert_eq!(config.unusual_key_file(), None);
        assert_eq!(
            read("AuthorizedKeysFile /etc/k/%u").unusual_key_file(),
            Some("/etc/k/%u")
        );
        assert_eq!(
            read("AuthorizedKeysFile .ssh/authorized_keys x").unusual_key_file(),
            None
        );
    }

    #[test]
    fn the_block_goes_first_and_leaves_no_trace() {
        let original = "# do sistema\r\nPort 22\r\n";
        let blocked = with_block(original, Some(password_options(false)));
        assert!(blocked.starts_with("# SSH Manager: início\r\nPasswordAuthentication no\r\n"));
        assert_eq!(read(&blocked).allows_passwords(true), Some(false));
        let again = with_block(&blocked, Some(password_options(true)));
        assert_eq!(again.matches(START).count(), 1);
        assert_eq!(with_block(&again, None), original);
        let broken = format!("{START}\nPort 22\n");
        assert_eq!(with_block(&broken, None), broken);
    }

    #[test]
    fn reads_what_is_in_effect() {
        let text = "port 22\npasswordauthentication no\nkbdinteractiveauthentication no\n";
        assert_eq!(effective_passwords(text), Some(false));
        assert_eq!(effective_passwords("port 22"), None);
    }
}
