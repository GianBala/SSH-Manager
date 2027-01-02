//! O que um administrador faz a pedido do usuário. É sempre uma das tarefas de [`AdminTask`].

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sshm_application::ports::{AdminTask, AuthorizedKey, Inspection, ServerError};
use sshm_domain::server_config::{effective_passwords, password_options, with_block};

use super::{config, incoming, system};
use crate::files;

const EXTRA_FOLDER: &str = "sshd_config.d";
/// O primeiro da pasta, porque vale o primeiro valor de cada opção.
const EXTRA_FILE: &str = "sshd_config.d/00-ssh-manager.conf";

/// Quem fez o pedido. O administrador que o autoriza pode ser outra pessoa.
#[derive(Serialize, Deserialize)]
pub struct Requester {
    /// Para saber que configuração vale para a conta.
    pub account: String,
    /// As chaves da conta ficam no arquivo que só um administrador vê.
    pub keys_protected: bool,
}

pub fn perform(task: &AdminTask, requester: &Requester) -> Result<Inspection, ServerError> {
    let account = &requester.account;
    let ports = || config::read().ports();
    match task {
        AdminTask::Inspect => {}
        AdminTask::TurnOn => {
            system::turn_on(ports)?;
            wait_for_server(&ports())?;
        }
        AdminTask::TurnOff => system::turn_off(&ports())?,
        AdminTask::AllowPublic(allowed) => system::allow_public(&ports(), *allowed)?,
        AdminTask::SetPasswords(allowed) => {
            has_way_in(*allowed, requester)?;
            set_passwords(&system::config_folder(), *allowed, &System { account })?;
        }
        AdminTask::Authorize(line) => protected_keys(requester)?.authorize(line)?,
        AdminTask::Revoke(line) => protected_keys(requester)?.revoke(line)?,
        AdminTask::SetLimits { line, options } => {
            protected_keys(requester)?.set_limits(line, options)?;
        }
        AdminTask::SetActive { line, active } => {
            protected_keys(requester)?.set_active(line, *active)?;
        }
        AdminTask::End(ids) => incoming::end_any(ids, &ports())?,
    }
    inspect(requester)
}

fn protected_keys(requester: &Requester) -> Result<super::KeysFile, ServerError> {
    let file = system::protected_keys(&config::read());
    file.filter(|_| requester.keys_protected)
        .ok_or(ServerError::Protected)
}

fn inspect(requester: &Requester) -> Result<Inspection, ServerError> {
    let config = config::read();
    let keys = protected_keys(requester).ok().map(|f| f.list());
    let installed = system::service().installed;
    let account = &requester.account;
    let effective = System { account }.effective();
    Ok(Inspection {
        ports: config.ports(),
        firewall: system::firewall(&config.ports()),
        passwords: installed
            .then(|| effective.or_else(|| config.allows_passwords(cfg!(not(windows)))))
            .flatten(),
        password_exceptions: config.allows_password_exceptions(cfg!(not(windows))),
        keys: keys.transpose()?,
    })
}

fn wait_for_server(ports: &[u16]) -> Result<(), ServerError> {
    for _ in 0..50 {
        if incoming::is_listening(ports) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let reason = "o servidor ligou, mas não está atendendo";
    Err(ServerError::Failed(reason.into()))
}

/// As chaves de cada usuário são conferidas antes do pedido; aqui, só as que ele não vê.
fn has_way_in(allowed: bool, requester: &Requester) -> Result<(), ServerError> {
    if allowed {
        return Ok(());
    }
    match protected_keys(requester) {
        Ok(file) if !file.list()?.iter().any(AuthorizedKey::is_way_in) => Err(ServerError::NoKey),
        _ => Ok(()),
    }
}

// --------------------------------------------------------------------- senhas

/// O servidor, visto por quem altera a configuração dele.
trait Server {
    /// Recusa uma configuração com erros.
    fn check(&self) -> Result<(), String>;
    /// Se a conta pode entrar com senha, na configuração gravada.
    fn effective(&self) -> Option<bool>;
    fn reload(&self) -> Result<(), String>;
}

struct System<'a> {
    account: &'a str,
}

impl Server for System<'_> {
    fn check(&self) -> Result<(), String> {
        system::check(&["-t"]).map(drop)
    }

    fn effective(&self) -> Option<bool> {
        // A vírgula separa os campos do pedido.
        let valid = !self.account.contains(|c: char| c == ',' || c.is_control());
        let who = format!("user={},host=localhost,addr=127.0.0.1", self.account);
        let output = if valid {
            system::check(&["-T", "-C", &who])
        } else {
            system::check(&["-T"])
        };
        effective_passwords(&output.ok()?)
    }

    fn reload(&self) -> Result<(), String> {
        system::reload()
    }
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Grava `text` se ele for outro. `None` apaga o arquivo.
fn write(path: &Path, before: Option<&str>, text: Option<&str>) -> io::Result<()> {
    match text {
        _ if before == text => Ok(()),
        Some(text) if before.is_some() => files::replace(path, text.as_bytes()),
        Some(text) => files::create_public(path, text.as_bytes()),
        None => std::fs::remove_file(path),
    }
}

/// Tira de uma cópia já guardada o acesso que o arquivo não dá. Ela nunca fica mais aberta do que estava,
/// e não conseguir não atrapalha o que a pessoa pediu.
#[cfg(unix)]
fn close_old_copy(main: &Path, copy: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let closed = std::fs::symlink_metadata(copy).and_then(|old| {
        let allowed = std::fs::metadata(main)?.permissions().mode();
        let mode = old.permissions().mode() & 0o777;
        if !old.is_file() || mode & !allowed == 0 {
            return Ok(());
        }
        std::fs::set_permissions(copy, PermissionsExt::from_mode(mode & allowed))
    });
    match closed {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            log::warn!("acesso à cópia do sshd_config: {}", e.kind());
        }
        _ => {}
    }
}

/// Permite ou bloqueia senhas, e confere se a mudança teve efeito. Se não teve, desfaz tudo.
///
/// O arquivo da pasta de extras é a melhor opção, porque atualizações do sistema não mexem nele.
/// Onde ele não funciona, as opções vão no começo do arquivo principal.
fn set_passwords(folder: &Path, allowed: bool, server: &impl Server) -> Result<(), ServerError> {
    let failed = |e: io::Error| ServerError::Config(e.to_string());
    let (main, extra) = (folder.join("sshd_config"), folder.join(EXTRA_FILE));
    let main_before = read(&main).map_err(failed)?;
    let extra_before = read(&extra).map_err(failed)?;
    let main_text = main_before.clone().unwrap_or_default();
    let options = password_options(allowed);

    let clean = with_block(&main_text, None);
    let mut attempts = Vec::new();
    if allowed {
        // Tirar o bloqueio do aplicativo costuma bastar.
        attempts.push((None, clean.clone()));
    }
    if folder.join(EXTRA_FOLDER).is_dir() && clean.contains(EXTRA_FOLDER) {
        attempts.push((Some(options), clean));
    }
    attempts.push((None, with_block(&main_text, Some(options))));

    let mut problem = "outra configuração vale mais que a do aplicativo".to_owned();
    for (extra_text, main_text) in attempts {
        let main_text = Some(main_text).filter(|t| main_before.is_some() || !t.is_empty());
        let written = write(&extra, extra_before.as_deref(), extra_text)
            .and_then(|()| write(&main, main_before.as_deref(), main_text.as_deref()))
            .map_err(|e| e.to_string());
        match written.and_then(|()| server.check()) {
            Ok(()) if server.effective() == Some(allowed) => {
                let copy = folder.join("sshd_config.ssh-manager.bak");
                if main_text != main_before
                    && let Some(before) = &main_before
                {
                    files::keep_copy(&main, &copy, before.as_bytes()).map_err(failed)?;
                }
                #[cfg(unix)]
                close_old_copy(&main, &copy);
                return server.reload().map_err(ServerError::Failed);
            }
            Ok(()) => {}
            Err(error) => problem = error,
        }
        // Volta ao que era antes da próxima tentativa.
        write(
            &extra,
            read(&extra).map_err(failed)?.as_deref(),
            extra_before.as_deref(),
        )
        .and_then(|()| {
            let now = read(&main)?;
            write(&main, now.as_deref(), main_before.as_deref())
        })
        .map_err(failed)?;
    }
    Err(ServerError::Config(problem))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;

    use sshm_domain::server_config::ServerConfig;

    use super::*;

    /// Lê os arquivos como o servidor leria.
    struct Fake {
        folder: PathBuf,
        broken: bool,
        reloads: Cell<u32>,
    }

    impl Server for Fake {
        fn check(&self) -> Result<(), String> {
            if self.broken {
                Err("linha 3".into())
            } else {
                Ok(())
            }
        }
        fn effective(&self) -> Option<bool> {
            let text = std::fs::read_to_string(self.folder.join("sshd_config")).unwrap();
            let included = |_: &str| {
                let mut files: Vec<_> = std::fs::read_dir(self.folder.join(EXTRA_FOLDER))
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .collect();
                files.sort();
                files
                    .iter()
                    .map(|f| std::fs::read_to_string(f).ok())
                    .collect()
            };
            ServerConfig::read(&text, &included).allows_passwords(false)
        }
        fn reload(&self) -> Result<(), String> {
            self.reloads.set(self.reloads.get() + 1);
            Ok(())
        }
    }

    fn server(main: &str, extras: &[(&str, &str)]) -> (tempfile::TempDir, Fake) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sshd_config"), main).unwrap();
        for (name, text) in extras {
            std::fs::create_dir_all(dir.path().join(EXTRA_FOLDER)).unwrap();
            std::fs::write(dir.path().join(EXTRA_FOLDER).join(name), text).unwrap();
        }
        let fake = Fake {
            folder: dir.path().to_owned(),
            broken: false,
            reloads: Cell::new(0),
        };
        (dir, fake)
    }

    const UBUNTU: &str = "Include /etc/ssh/sshd_config.d/*.conf\nUsePAM yes\n";

    #[cfg(unix)]
    #[test]
    fn closes_an_old_copy_even_when_the_main_file_stays() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, fake) = server(
            UBUNTU,
            &[("50-cloud-init.conf", "PasswordAuthentication yes\n")],
        );
        let (main, copy) = (
            dir.path().join("sshd_config"),
            dir.path().join("sshd_config.ssh-manager.bak"),
        );
        // O acesso do arquivo, o da cópia antes e o dela depois: nunca mais aberto do que estava.
        for (file, before, after) in [
            (0o600, 0o644, 0o600),
            (0o640, 0o644, 0o640),
            (0o644, 0o600, 0o600),
            (0o644, 0o644, 0o644),
        ] {
            std::fs::write(&copy, "de antes").unwrap();
            for (path, mode) in [(&main, file), (&copy, before)] {
                std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
            }
            set_passwords(dir.path(), false, &fake).unwrap();
            assert_eq!(std::fs::read_to_string(&main).unwrap(), UBUNTU);
            assert_eq!(std::fs::read_to_string(&copy).unwrap(), "de antes");
            let mode = std::fs::metadata(&copy).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, after, "{file:o} {before:o}");
        }
    }

    #[test]
    fn uses_the_extra_folder_and_leaves_no_trace() {
        let (dir, fake) = server(
            UBUNTU,
            &[("50-cloud-init.conf", "PasswordAuthentication yes\n")],
        );
        set_passwords(dir.path(), false, &fake).unwrap();
        assert_eq!(fake.effective(), Some(false));
        let main = || std::fs::read_to_string(dir.path().join("sshd_config")).unwrap();
        assert_eq!(main(), UBUNTU);
        set_passwords(dir.path(), true, &fake).unwrap();
        assert_eq!(fake.effective(), Some(true));
        assert!(!dir.path().join(EXTRA_FILE).exists());
        assert_eq!((main().as_str(), fake.reloads.get()), (UBUNTU, 2));
    }

    #[test]
    fn falls_back_to_the_main_file() {
        // No Windows não há a pasta; neste outro, o arquivo principal decide antes de incluí-la.
        for main in [
            "Port 22\r\n",
            "PasswordAuthentication yes\nInclude sshd_config.d/*.conf\n",
        ] {
            let (dir, fake) = server(main, &[("90-x.conf", "Port 22\n")]);
            set_passwords(dir.path(), false, &fake).unwrap();
            assert_eq!(fake.effective(), Some(false));
            assert!(!dir.path().join(EXTRA_FILE).exists());
            let copy = std::fs::read_to_string(dir.path().join("sshd_config.ssh-manager.bak"));
            assert_eq!(copy.unwrap(), main);
            set_passwords(dir.path(), true, &fake).unwrap();
            let after = std::fs::read_to_string(dir.path().join("sshd_config")).unwrap();
            assert_eq!(after, main);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_copy_of_a_closed_configuration_is_closed() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, fake) = server("Port 22\n", &[]);
        let main = dir.path().join("sshd_config");
        std::fs::set_permissions(&main, PermissionsExt::from_mode(0o600)).unwrap();
        set_passwords(dir.path(), false, &fake).unwrap();
        for name in ["sshd_config", "sshd_config.ssh-manager.bak"] {
            let file = std::fs::metadata(dir.path().join(name)).unwrap();
            assert_eq!(file.permissions().mode() & 0o777, 0o600, "{name}");
        }
    }

    #[test]
    fn unblocks_what_someone_else_blocked() {
        let (dir, fake) = server("PasswordAuthentication no\n", &[]);
        set_passwords(dir.path(), true, &fake).unwrap();
        assert_eq!(fake.effective(), Some(true));
    }

    #[test]
    fn a_refused_configuration_goes_back() {
        let (dir, mut fake) = server(UBUNTU, &[("50-x.conf", "Port 22\n")]);
        fake.broken = true;
        let result = set_passwords(dir.path(), false, &fake);
        assert_eq!(result, Err(ServerError::Config("linha 3".into())));
        let main = std::fs::read_to_string(dir.path().join("sshd_config")).unwrap();
        assert_eq!((main.as_str(), fake.reloads.get()), (UBUNTU, 0));
        assert!(!dir.path().join(EXTRA_FILE).exists());
    }
}
