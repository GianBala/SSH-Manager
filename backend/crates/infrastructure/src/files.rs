//! Gravação segura de arquivos: sem sobrescrever por engano, sem deixar arquivo pela metade
//! e sem abrir leitura para outros usuários.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Cria um arquivo legível só pelo usuário. Falha se ele já existir.
pub fn create_private(path: &Path, content: &[u8]) -> io::Result<()> {
    let file = create_new(path, 0o600)?;
    let written = restrict(path).and_then(|()| write_all(file, content));
    if written.is_err() {
        let _ = std::fs::remove_file(path);
    }
    written
}

/// Cria um arquivo comum. Falha se ele já existir.
pub fn create_public(path: &Path, content: &[u8]) -> io::Result<()> {
    let file = create_new(path, 0o644)?;
    let written = write_all(file, content);
    if written.is_err() {
        let _ = std::fs::remove_file(path);
    }
    written
}

/// Troca o conteúdo de uma vez: quem lê encontra o arquivo antigo ou o novo, nunca um pedaço.
pub fn replace(path: &Path, content: &[u8]) -> io::Result<()> {
    // Seguir o link evita trocá-lo por um arquivo comum.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    temporary.write_all(content)?;
    temporary.as_file().sync_all()?;
    if let Ok(existing) = std::fs::metadata(&path) {
        temporary
            .as_file()
            .set_permissions(existing.permissions())?;
    }
    temporary.persist(&path)?;
    Ok(())
}

/// Guarda em `copy` um conteúdo de `original`, com o mesmo acesso dele.
pub fn keep_copy(original: &Path, copy: &Path, content: &[u8]) -> io::Result<()> {
    let permissions = std::fs::metadata(original)?.permissions();
    let dir = copy.parent().ok_or(io::ErrorKind::InvalidInput)?;
    // O arquivo temporário nasce fechado. Trocar a cópia anterior por ele corrige também o acesso dela.
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    temporary.write_all(content)?;
    temporary.as_file().sync_all()?;
    temporary.as_file().set_permissions(permissions)?;
    temporary.persist(copy)?;
    Ok(())
}

/// Cria a pasta, se preciso, com acesso só para o usuário.
pub fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Prepara uma pasta que é só do aplicativo. Se ela já existia aberta a outros usuários, é fechada.
///
/// Não serve para o `~/.ssh`, que é do usuário e pode ter sido aberto por ele de propósito.
pub fn app_dir(path: &Path) -> io::Result<()> {
    private_dir(path)?;
    #[cfg(unix)]
    close(path);
    Ok(())
}

/// Há discos que não guardam permissões, e neles o aplicativo precisa continuar abrindo.
#[cfg(unix)]
fn close(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let closed = std::fs::metadata(path).and_then(|folder| {
        let mode = folder.permissions().mode();
        if mode & 0o077 == 0 {
            return Ok(());
        }
        std::fs::set_permissions(path, PermissionsExt::from_mode(mode & 0o7700))
    });
    if let Err(error) = closed {
        log::warn!("acesso a uma pasta do aplicativo: {}", error.kind());
    }
}

fn lock_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// Espera a vez entre as cópias do aplicativo, que vale até o arquivo devolvido ser fechado.
pub fn lock(path: &Path) -> io::Result<File> {
    let file = lock_file(path)?;
    match file.lock() {
        // Há discos de rede sem travas. Neles, continua valendo só a troca de uma vez.
        Err(e) if e.kind() != io::ErrorKind::Unsupported => Err(e),
        _ => Ok(file),
    }
}

/// Avisa às outras cópias do aplicativo, enquanto existir, que a pasta de dados está em uso.
pub struct InUse(File);

impl InUse {
    /// Executa `alone` só se nenhuma outra cópia do aplicativo estiver aberta.
    pub fn claim(path: &Path, alone: impl FnOnce()) -> io::Result<Self> {
        let file = lock_file(path)?;
        if file.try_lock().is_ok() {
            alone();
            file.unlock()?;
        }
        file.lock_shared()?;
        Ok(Self(file))
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn create_new(path: &Path, _mode: u32) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, _mode);
    options.open(path)
}

fn write_all(mut file: File, content: &[u8]) -> io::Result<()> {
    file.write_all(content)?;
    file.sync_all()
}

/// No Unix a permissão já foi definida na criação.
#[cfg(unix)]
fn restrict(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// No Windows, retira as permissões herdadas da pasta e deixa só as do usuário. Em uma pasta que não
/// passa as dela adiante, o sistema e os administradores ganham as próprias, que também saem.
#[cfg(windows)]
fn restrict(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let variable = |name| std::env::var(name).map_err(io::Error::other);
    let user = format!("{}\\{}", variable("USERDOMAIN")?, variable("USERNAME")?);
    // Caminho completo, para não executar outro `icacls` que esteja no PATH.
    let icacls = Path::new(&variable("SystemRoot")?).join("System32\\icacls.exe");
    let output = std::process::Command::new(icacls)
        .arg(path)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("{user}:F"))
        .args(["/remove:g", "*S-1-5-18", "*S-1-5-32-544"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            "não foi possível restringir o acesso ao arquivo",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chave");
        create_private(&path, b"um").unwrap();
        let again = create_private(&path, b"dois").unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"um");
    }

    #[test]
    fn replaces_the_whole_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dados");
        replace(&path, b"conteudo antigo e longo").unwrap();
        replace(&path, b"novo").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"novo");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn only_the_first_copy_of_the_app_is_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("em-uso");
        let claim = || {
            let mut alone = false;
            let guard = InUse::claim(&path, || alone = true).unwrap();
            (guard, alone)
        };
        let (first, alone) = claim();
        assert!(alone);
        let (second, alone) = claim();
        assert!(!alone);
        drop(first);
        assert!(!claim().1);
        drop(second);
        assert!(claim().1);
    }

    #[cfg(unix)]
    #[test]
    fn private_files_belong_only_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(".ssh");
        private_dir(&folder).unwrap();
        create_private(&folder.join("chave"), b"x").unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&folder), mode(&folder.join("chave"))), (0o700, 0o600));
    }

    #[cfg(unix)]
    #[test]
    fn only_the_folders_of_the_app_are_closed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        let open = |name: &str, mode: u32| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).unwrap();
            folder
        };
        let (data, ssh) = (open("dados", 0o2775), open(".ssh", 0o755));
        app_dir(&data).unwrap();
        private_dir(&ssh).unwrap();
        assert_eq!((mode(&data), mode(&ssh)), (0o2700, 0o755));
        let new = dir.path().join("a/b");
        app_dir(&new).unwrap();
        assert_eq!(mode(&new), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_is_as_closed_as_the_original() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (original, copy) = (dir.path().join("config"), dir.path().join("config.bak"));
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        std::fs::write(&original, "novo").unwrap();
        // Uma cópia aberta, feita antes, também é corrigida.
        std::fs::write(&copy, "de antes").unwrap();
        for expected in [0o600, 0o640, 0o644] {
            std::fs::set_permissions(&original, PermissionsExt::from_mode(expected)).unwrap();
            keep_copy(&original, &copy, b"antigo").unwrap();
            assert_eq!(mode(&copy), expected);
            assert_eq!(std::fs::read(&copy).unwrap(), b"antigo");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn private_files_belong_only_to_the_user() {
        let dir = tempfile::tempdir().unwrap();
        // Sem nada a herdar, o Windows dá ao arquivo novo permissões próprias.
        let user = format!("{}:F", std::env::var("USERNAME").unwrap());
        let alone = std::process::Command::new("icacls")
            .arg(dir.path())
            .args(["/inheritance:r", "/grant:r", &user])
            .output()
            .unwrap();
        assert!(alone.status.success());
        let path = dir.path().join("chave");
        create_private(&path, b"x").unwrap();
        let listed = std::process::Command::new("icacls")
            .arg(&path)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&listed.stdout).into_owned();
        assert_eq!(text.matches(":(").count(), 1, "{text}");
        assert!(!text.contains("(I)"), "não pode herdar permissões: {text}");
    }
}
