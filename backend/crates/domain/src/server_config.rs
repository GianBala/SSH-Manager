//! O que interessa do `sshd_config`, a configuração do servidor SSH.

use crate::external::SSH_PORT;
use crate::ssh_config::{split_option, words};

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
    /// Havia um arquivo que não pôde ser lido, e ele pode ter exceções.
    unread: bool,
    /// As portas não puderam ser lidas.
    ports_unread: bool,
    /// Um `Match` aceita senha, ou o modo interativo, para alguns casos.
    password_exception: bool,
    keyboard_exception: bool,
    key_files: Option<String>,
    /// Os que valem só em um `Match`.
    other_key_files: Vec<String>,
    /// Um programa também diz que chaves entram.
    keys_command: Option<String>,
    other_keys_commands: Vec<String>,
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

    /// Há uma configuração, mas só um administrador pode ler, como no Fedora. O que o sistema costuma
    /// usar continua valendo; o resto fica em dúvida.
    pub fn unreadable(self) -> Self {
        Self {
            doubtful: true,
            unread: true,
            ports_unread: true,
            ..self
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
                            None => {
                                self.doubtful |= self.password.is_none();
                                self.unread = true;
                            }
                        }
                    }
                }
                "authorizedkeysfile" if value.contains("administrators_authorized_keys") => {
                    self.admin_keys = true;
                }
                "passwordauthentication" if conditional => {
                    self.password_exception |= is_yes(&value)
                }
                "kbdinteractiveauthentication" | "challengeresponseauthentication"
                    if conditional =>
                {
                    self.keyboard_exception |= is_yes(&value);
                }
                "authorizedkeysfile" if conditional => self.other_key_files.push(value),
                "authorizedkeyscommand" if conditional => self.other_keys_commands.push(value),
                _ if conditional => {}
                "authorizedkeyscommand" => {
                    self.keys_command.get_or_insert(value);
                }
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

    /// Se [`Self::ports`] é só um palpite, a porta de costume.
    pub fn guesses_ports(&self) -> bool {
        self.ports_unread
    }

    /// As portas, ou as que alguém com permissão viu, se aqui só dá para supor.
    pub fn ports_or(&self, seen: &[u16]) -> Vec<u16> {
        if self.guesses_ports() && !seen.is_empty() {
            seen.to_vec()
        } else {
            self.ports()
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

    /// Se, com as senhas recusadas, algum caso ainda as aceita, como uma conta ou uma rede. `None` se
    /// não dá para saber.
    pub fn allows_password_exceptions(&self, keyboard: bool) -> Option<bool> {
        if self.password_exception || (keyboard && self.keyboard_exception) {
            return Some(true);
        }
        (!self.unread).then_some(false)
    }

    /// Todos os arquivos de onde o servidor pode ler chaves, como estão na configuração.
    pub fn key_files(&self) -> Vec<String> {
        // O padrão do servidor tem um segundo arquivo, fácil de esquecer.
        let main = self.key_files.as_deref();
        let main = main.unwrap_or(".ssh/authorized_keys .ssh/authorized_keys2");
        let all = std::iter::once(main).chain(self.other_key_files.iter().map(String::as_str));
        all.flat_map(words).filter(|f| !is_none(f)).collect()
    }

    /// Os programas que também dizem ao servidor que chaves entram.
    pub fn keys_commands(&self) -> impl Iterator<Item = &str> {
        let all = self.keys_command.iter().chain(&self.other_keys_commands);
        all.map(|c| c.trim()).filter(|c| !is_none(c))
    }

    /// O arquivo de onde o servidor lê as chaves, se não for o de costume.
    pub fn unusual_key_file(&self) -> Option<&str> {
        let files = self.key_files.as_deref()?;
        let usual = [".ssh/authorized_keys", "%h/.ssh/authorized_keys"];
        let found = files.split_whitespace().any(|f| usual.contains(&f));
        (!found).then_some(files)
    }
}

fn is_none(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("none")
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
    fn an_unreadable_configuration_assumes_nothing() {
        let config = ServerConfig::default().unreadable();
        assert_eq!(config.allows_passwords(true), None);
        assert_eq!(config.allows_password_exceptions(true), None);
        assert_eq!((config.ports(), config.guesses_ports()), (vec![22], true));
        assert_eq!(config.unusual_key_file(), None);
        assert!(!read("").guesses_ports());
        assert_eq!(config.ports_or(&[2200]), [2200]);
        assert_eq!(config.ports_or(&[]), [22]);
        assert_eq!(read("Port 2222").ports_or(&[2200]), [2222]);
        // No Windows, as chaves dos administradores continuam no arquivo deles.
        assert!(ServerConfig::windows_default().unreadable().admin_keys);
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

    #[test]
    fn finds_who_can_still_use_a_password() {
        let read = |text: &str, file: Option<&str>| {
            ServerConfig::read(text, &|_: &str| vec![file.map(str::to_owned)])
        };
        let exceptions =
            |text: &str, file: Option<&str>| read(text, file).allows_password_exceptions(true);
        let home = "PasswordAuthentication no\nKbdInteractiveAuthentication no\nMatch User bia\n";
        for allowed in [
            "PasswordAuthentication yes",
            "KbdInteractiveAuthentication yes",
        ] {
            let text = format!("{home}{allowed}\n");
            assert_eq!(read(&text, None).allows_passwords(true), Some(false));
            assert_eq!(exceptions(&text, None), Some(true), "{allowed}");
        }
        // Sem nada que as libere.
        let harmless = format!("{home}PasswordAuthentication no\nX11Forwarding yes\n");
        assert_eq!(exceptions(&harmless, None), Some(false));
        // O modo interativo não existe no Windows.
        let keyboard = read(&format!("{home}KbdInteractiveAuthentication yes"), None);
        assert_eq!(keyboard.allows_password_exceptions(false), Some(false));
        // Em um arquivo incluído, que pode não ser legível.
        let including = "PasswordAuthentication no\nInclude x\n";
        let extra = "Match Address 192.168.0.0/16\nPasswordAuthentication yes\n";
        assert_eq!(exceptions(including, Some(extra)), Some(true));
        assert_eq!(exceptions(including, None), None);
    }

    #[test]
    fn lists_every_source_of_keys() {
        let read = |text: &str| ServerConfig::read(text, &|_: &str| vec![]);
        let usual = [".ssh/authorized_keys", ".ssh/authorized_keys2"];
        assert_eq!(read("Port 22").key_files(), usual);
        let config = read(
            "AuthorizedKeysFile .ssh/authorized_keys \"/etc/minhas chaves/%u\"\n\
             AuthorizedKeysCommand none\nMatch User ana\nAuthorizedKeysFile none /srv/ana\n",
        );
        let files = [usual[0], "/etc/minhas chaves/%u", "/srv/ana"];
        assert_eq!(config.key_files(), files);
        assert_eq!(config.keys_commands().count(), 0);
        let config = read("AuthorizedKeysCommand /x %u\nMatch User ana\nAuthorizedKeysCommand /y");
        assert_eq!(config.keys_commands().collect::<Vec<_>>(), ["/x %u", "/y"]);
    }
}
