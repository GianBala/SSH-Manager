//! Arquivos do servidor por SFTP.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use sshm_application::connections::OpenError;
use sshm_application::files::{Files, FilesError};
use sshm_application::terminal_sessions::SessionId;
use sshm_application::transfers::{
    OnConflict, Place, Request, TransferState, TransferStatus, Transfers,
};
use sshm_domain::files::{Entry, EntryKind};
use sshm_domain::host::HostAuth;
use sshm_domain::key::KeyKind;
use sshm_infrastructure::local_files::LocalFiles;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::app::*;

#[derive(Clone, Copy)]
enum Direction {
    Upload,
    Download,
}

impl Direction {
    fn places(self, session: SessionId) -> (Place, Place) {
        match self {
            Self::Upload => (None, Some(session)),
            Self::Download => (Some(session), None),
        }
    }
}

struct Setup {
    app: App,
    terminal: Opened,
    files: Arc<Files>,
    transfers: Transfers,
    /// Pasta só deste teste no servidor.
    folder: String,
}

impl Setup {
    async fn new(port: u16, name: &str) -> Self {
        let app = App::new();
        let host = app.host_with_password(port).await;
        let terminal = app.open(&host).await.unwrap();
        let folder = format!("/home/teste/{name}");
        terminal
            .send(&format!(
                "rm -rf {folder}; mkdir {folder}; cd {folder}; echo pron$((1))to\n"
            ))
            .await;
        terminal.wait_for("pron1to").await;
        let local = Arc::new(LocalFiles::new(app.dir.path().into()));
        let files = Arc::new(Files::new(Arc::clone(&app.sessions), local));
        Self {
            transfers: Transfers::new(Arc::clone(&files), Arc::clone(&app.user) as _),
            files,
            folder,
            terminal,
            app,
        }
    }

    fn session(&self) -> SessionId {
        self.terminal.id
    }

    fn here(&self, name: &str) -> std::path::PathBuf {
        self.app.dir.path().join(name)
    }

    /// Executa no servidor e espera terminar.
    async fn shell(&self, command: &str, expected: &str) {
        self.terminal.send(&format!("{command}\n")).await;
        self.terminal.wait_for(expected).await;
    }

    async fn entry(&self, name: &str) -> Entry {
        let listed = self.files.list(Some(self.session()), Some(&self.folder));
        let entries = listed.await.unwrap().entries;
        entries.into_iter().find(|e| e.name == name).unwrap()
    }

    async fn start(&self, direction: Direction, source: &str, folder: &str) -> u64 {
        let (from, to) = direction.places(self.session());
        let request = Request {
            from,
            to,
            sources: vec![source.into()],
            folder: folder.into(),
            on_conflict: OnConflict::Replace,
        };
        self.transfers.start(request).await.unwrap()
    }

    async fn wait(&self, until: impl Fn(&TransferStatus) -> bool) -> TransferStatus {
        let mut updates = self.app.user.transfers.subscribe();
        let wait = updates.wait_for(|s| s.as_ref().is_some_and(&until));
        let status = tokio::time::timeout(Duration::from_secs(30), wait).await;
        status.unwrap().unwrap().clone().unwrap()
    }

    async fn copy(&self, direction: Direction, source: &str, folder: &str) -> TransferStatus {
        let id = self.start(direction, source, folder).await;
        let status = self.wait(|s| s.id == id && is_over(s)).await;
        assert_eq!(status.state, TransferState::Done, "{status:?}");
        status
    }
}

fn is_over(status: &TransferStatus) -> bool {
    !matches!(
        status.state,
        TransferState::Preparing | TransferState::Running
    )
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn folders_go_and_come_back_identical() {
    let s = Setup::new(COMMON, "ida-e-volta").await;
    let source = s.here("pasta");
    std::fs::create_dir_all(source.join("dentro/mais")).unwrap();
    let content: Vec<u8> = (0..1_500_000_u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(source.join("dentro/grande"), &content).unwrap();
    std::fs::write(source.join("vazio"), b"").unwrap();
    for i in 0..40 {
        std::fs::write(source.join(format!("dentro/mais/ação {i}")), format!("{i}")).unwrap();
    }

    let sent = s.copy(Direction::Upload, text(&source), &s.folder).await;
    assert_eq!((sent.done_files, sent.done_bytes), (42, sent.total_bytes));
    s.shell(
        "find . -type f | wc -l; find . -name '*.parte' | wc -l; echo f$((1))m",
        "f1m",
    )
    .await;
    s.terminal.wait_for("42\r\n0\r\n").await;

    std::fs::create_dir(s.here("volta")).unwrap();
    let from = format!("{}/pasta", s.folder);
    s.copy(Direction::Download, &from, text(&s.here("volta")))
        .await;
    let back = s.here("volta").join("pasta");
    assert!(std::fs::read(back.join("dentro/grande")).unwrap() == content);
    assert_eq!(
        std::fs::read(back.join("dentro/mais/ação 39")).unwrap(),
        b"39"
    );
    let modified = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
    let difference = modified(&source.join("vazio"))
        .duration_since(modified(&back.join("vazio")))
        .unwrap();
    assert!(difference < Duration::from_secs(1), "{difference:?}");

    s.files.delete(s.session(), &[from]).await.unwrap();
    s.shell("ls -A | wc -l; echo f$((2))m", "f2m").await;
    s.terminal.wait_for("\r0\r\nf2m").await;
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn replacing_keeps_the_link_and_the_permissions() {
    let s = Setup::new(COMMON, "troca").await;
    s.shell(
        "echo antigo > real; chmod 640 real; ln -s real atalho; ln -s nada quebrado; echo o$((1))k",
        "o1k",
    )
    .await;
    std::fs::write(s.here("atalho"), "novo").unwrap();
    s.copy(Direction::Upload, text(&s.here("atalho")), &s.folder)
        .await;
    s.shell("cat real; stat -c %a:%F atalho real; echo o$((2))k", "o2k")
        .await;
    s.terminal.wait_for("novo").await;
    s.terminal.wait_for("640:regular file").await;
    s.terminal.wait_for("symbolic link").await;

    let link = s.entry("atalho").await;
    assert_eq!(
        (link.kind, link.link, link.size),
        (EntryKind::File, true, 4)
    );
    assert_eq!(s.entry("quebrado").await.kind, EntryKind::Other);
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn manages_remote_files() {
    let s = Setup::new(COMMON, "manuseio").await;
    let (files, id, folder) = (&s.files, s.session(), s.folder.as_str());
    files.create_folder(id, folder, "nova pasta").await.unwrap();
    let again = files.create_folder(id, folder, "nova pasta").await;
    assert_eq!(
        again.unwrap_err().to_string(),
        "“nova pasta”: já existe algo com esse nome"
    );
    s.shell("echo 1 > a; echo 2 > b; echo o$((1))k", "o1k")
        .await;
    let path = |name: &str| format!("{folder}/{name}");
    let occupied = files.rename(id, &path("a"), "b").await;
    assert_eq!(
        occupied.unwrap_err().to_string(),
        "“b”: já existe algo com esse nome"
    );
    files.rename(id, &path("a"), "c").await.unwrap();
    files
        .move_to(id, &[path("c")], &path("nova pasta"))
        .await
        .unwrap();
    files
        .set_mode(id, &[path("nova pasta")], 0o750, true)
        .await
        .unwrap();
    assert_eq!(s.entry("nova pasta").await.mode, Some(0o750));
    s.shell("stat -c %a:%n 'nova pasta/c'", "640:nova pasta/c")
        .await;
    let denied = files.list(Some(id), Some("/root")).await;
    assert_eq!(denied.unwrap_err().to_string(), "“/root”: sem permissão");
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn single_channel_server_still_has_files() {
    let s = Setup::new(ONE_CHANNEL, "um-canal").await;
    let listed = s.files.list(Some(s.session()), None).await.unwrap();
    assert_eq!(listed.path, "/home/teste");
    s.shell("echo sigo $((40+2))", "sigo 42").await;
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn big_file_is_fast_and_cancelling_leaves_no_trace() {
    let s = Setup::new(COMMON, "grande").await;
    let size = 60 * 1024 * 1024;
    std::fs::write(s.here("grande"), vec![7; size]).unwrap();
    let start = Instant::now();
    s.copy(Direction::Upload, text(&s.here("grande")), &s.folder)
        .await;
    let up = start.elapsed();
    std::fs::create_dir(s.here("volta")).unwrap();
    let from = format!("{}/grande", s.folder);
    let start = Instant::now();
    s.copy(Direction::Download, &from, text(&s.here("volta")))
        .await;
    println!("60 MB: envio {up:?}, recebimento {:?}", start.elapsed());
    assert_eq!(
        std::fs::metadata(s.here("volta/grande")).unwrap().len(),
        size as u64
    );

    std::fs::rename(s.here("grande"), s.here("outro")).unwrap();
    let id = s
        .start(Direction::Upload, text(&s.here("outro")), &s.folder)
        .await;
    s.wait(|t| t.id == id && t.done_bytes > 0).await;
    s.transfers.cancel(id);
    let status = s.wait(|t| t.id == id && is_over(t)).await;
    assert_eq!(status.state, TransferState::Cancelled);
    s.shell("ls -A | tr '\\n' ,; rm -f grande; echo f$((1))m", "f1m")
        .await;
    s.terminal.wait_for("\rgrande,f1m").await;
}

/// Entra com uma chave que o servidor limita com `options`. Ela fica em um arquivo próprio, porque
/// outro teste deixa o principal sem a quebra final.
pub async fn limited(name: &str, options: &str) -> (App, Opened, Arc<Files>) {
    let app = App::new();
    let host = app.host_with_password(COMMON).await;
    let owner = app.open(&host).await.unwrap();
    let name = key_name(name);
    let key = app.keys.generate(name.clone(), KeyKind::Ed25519, None);
    let line = key.await.unwrap().public.unwrap().line;
    owner
        .send(&format!(
            "umask 077; echo '{options} {line}' >> ~/.ssh/limitadas; echo pron$((1))to\n"
        ))
        .await;
    owner.wait_for("pron1to").await;
    let host = app.host(COMMON, HostAuth::Key(name)).await;
    let session = app.open(&host).await.unwrap();
    let local = Arc::new(LocalFiles::new(app.dir.path().into()));
    let files = Arc::new(Files::new(Arc::clone(&app.sessions), local));
    (app, session, files)
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn key_limited_to_files_opens_them_without_a_terminal() {
    // O segundo servidor de arquivos espera calado, como o do Windows.
    for (name, options, writes) in [
        ("so-le", r#"restrict,command="internal-sftp -R""#, false),
        (
            "grava",
            r#"restrict,command="/usr/lib/ssh/sftp-server""#,
            true,
        ),
    ] {
        let (_app, session, files) = limited(name, options).await;
        assert!(*session.screen.refused.borrow());
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(!session.ended(), "{name}: a sessão acabou");
        let id = session.id;
        let home = files.list(Some(id), None).await.unwrap().path;
        assert_eq!(home, "/home/teste");
        let folder = format!("limitada-{}", std::process::id());
        let created = files.create_folder(id, &home, &folder).await;
        assert_eq!(created.is_ok(), writes, "{name}: {created:?}");
        if writes {
            let path = format!("{home}/{folder}");
            files.delete(id, &[path]).await.unwrap();
        } else {
            let error = created.unwrap_err().to_string();
            assert!(error.ends_with("sem permissão"), "{error}");
        }
    }
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn key_limited_to_tunnels_has_neither_terminal_nor_files() {
    let options = r#"restrict,port-forwarding,command="exit 1""#;
    let (_app, session, files) = limited("tuneis", options).await;
    assert!(*session.screen.refused.borrow());
    let error = files.list(Some(session.id), None).await.unwrap_err();
    assert!(error.to_string().contains("não libera"), "{error}");
    assert!(!session.ended());
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn key_limited_to_a_command_runs_it_once() {
    let mark = format!("/tmp/vezes-{}", std::process::id());
    let options = format!(r#"restrict,command="echo x >> {mark}; wc -l {mark}""#);
    let (_app, session, _files) = limited("comando", &options).await;
    session.wait_for(&format!("1 {mark}")).await;
    assert!(*session.screen.refused.borrow());
    assert!(!session.ended());
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn key_limited_to_an_interactive_command_does_not_wait_for_files_forever() {
    let options = r#"restrict,pty,command="bash --norc""#;
    let (_app, session, files) = limited("interativo", options).await;
    assert!(!*session.screen.refused.borrow());
    let listing = files.list(Some(session.id), None);
    let listing = tokio::time::timeout(Duration::from_secs(15), listing).await;
    let error = listing.expect("ficou esperando").unwrap_err();
    assert!(error.to_string().contains("não libera"), "{error}");
    session.send("echo sigo $((40+2))\n").await;
    session.wait_for("sigo 42").await;
}

/// Caminho até o servidor que cai de uma vez depois de levar certa quantidade de bytes.
async fn fragile_path(allowed: Arc<AtomicI64>) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let far = TcpStream::connect(("127.0.0.1", COMMON)).await.unwrap();
            let allowed = Arc::clone(&allowed);
            tokio::spawn(async move {
                let ((mut near_in, mut near_out), (mut far_in, mut far_out)) =
                    (near.into_split(), far.into_split());
                let going = async {
                    let mut data = vec![0; 16 * 1024];
                    while let Ok(read @ 1..) = near_in.read(&mut data).await {
                        let read_bytes = i64::try_from(read).unwrap();
                        if allowed.fetch_sub(read_bytes, Ordering::Relaxed) < read_bytes
                            || far_out.write_all(&data[..read]).await.is_err()
                        {
                            break;
                        }
                    }
                };
                tokio::select! {
                    () = going => {}
                    _ = tokio::io::copy(&mut far_in, &mut near_out) => {}
                }
            });
        }
    });
    port
}

#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn a_drop_leaves_nothing_behind_after_trying_again() {
    let s = Setup::new(COMMON, "queda").await;
    s.shell("mkdir fotos; echo antiga > fotos/0; echo f$((1))m", "f1m")
        .await;
    let source = s.here("fotos");
    std::fs::create_dir(&source).unwrap();
    for i in 0..8 {
        std::fs::write(source.join(i.to_string()), vec![b'x'; 2_000_000]).unwrap();
    }
    let allowed = Arc::new(AtomicI64::new(i64::MAX));
    let host = s
        .app
        .host_with_password(fragile_path(Arc::clone(&allowed)).await)
        .await;
    let terminal = s.app.open(&host).await.unwrap();
    let request = Request {
        from: None,
        to: Some(terminal.id),
        sources: vec![text(&source).into()],
        folder: s.folder.clone(),
        on_conflict: OnConflict::KeepBoth,
    };
    allowed.store(6_000_000, Ordering::Relaxed);
    let id = s.transfers.start(request).await.unwrap();
    let failed = s.wait(|t| t.id == id && is_over(t)).await;
    assert_eq!(failed.state, TransferState::Failed, "{failed:?}");
    let count = "echo partes $(find . -name '.ssh-manager-*' | wc -l)";
    s.shell(&format!("{count}; echo f$((2))m"), "f2m").await;
    s.terminal.wait_for("partes 8").await;

    allowed.store(i64::MAX, Ordering::Relaxed);
    let terminal = s.app.open(&host).await.unwrap();
    let id = s
        .transfers
        .retry(id, None, Some(terminal.id))
        .await
        .unwrap();
    let done = s.wait(|t| t.id == id && is_over(t)).await;
    assert_eq!(done.state, TransferState::Done, "{done:?}");
    s.shell(
        &format!("{count}; cat fotos/0; ls; ls 'fotos (2)' | wc -l; echo f$((3))m"),
        "f3m",
    )
    .await;
    s.terminal.wait_for("partes 0\r\nantiga\r\n").await;
    let listed = s.files.list(Some(s.session()), Some(&s.folder)).await;
    let mut names: Vec<_> = listed
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.name)
        .collect();
    names.sort();
    assert_eq!(names, ["fotos", "fotos (2)"]);
}

/// Os dois endereços são do mesmo contêiner, o que também imita dois cadastros de um só servidor.
#[tokio::test]
#[ignore = "precisa do servidor SSH de teste"]
async fn copies_between_two_servers() {
    let s = Setup::new(COMMON, "entre-dois").await;
    let other = s.app.host_with_password(CLASSIC_ONLY).await;
    let Err(OpenError::UnknownServer { presented }) = s.app.sessions.open_files(&other).await
    else {
        panic!("a identidade precisa ser confirmada antes");
    };
    let fingerprint = presented.fingerprint;
    s.app
        .connections
        .trust(&other, &fingerprint, false)
        .unwrap();
    let other = s.app.sessions.open_files(&other).await.unwrap();
    s.shell(
        "mkdir -p a/b/vazia destino; head -c 3000000 /dev/urandom > a/grande; \
         echo oi > 'a/b/com espaço'; chmod 750 a/grande; ln -s /etc a/atalho; echo f$((1))m",
        "f1m",
    )
    .await;
    let copy = async |from: Place, to: Place, source: &str, folder: &str| {
        let request = Request {
            from,
            to,
            sources: vec![format!("{}/{source}", s.folder)],
            folder: format!("{}/{folder}", s.folder),
            on_conflict: OnConflict::Replace,
        };
        s.transfers.start(request).await
    };
    let here = Some(s.session());
    let id = copy(here, Some(other), "a", "destino").await.unwrap();
    let done = s.wait(|t| t.id == id && is_over(t)).await;
    assert_eq!(done.state, TransferState::Done, "{done:?}");
    assert_eq!((done.done_files, done.skipped), (2, 1));
    assert_eq!((done.from, done.to), (here, Some(other)));
    s.shell(
        "rm a/atalho; diff -r a destino/a && stat -c %a destino/a/grande; echo f$((2))m",
        "f2m",
    )
    .await;
    s.terminal.wait_for("750\r\nf2m").await;

    // Pelo mesmo endereço, a pasta não vai para dentro dela. Por outro, termina assim mesmo.
    let inside = copy(here, here, "a", "a/b").await;
    assert!(matches!(inside, Err(FilesError::IntoItself)));
    let id = copy(here, Some(other), "a", "a/b").await.unwrap();
    let done = s.wait(|t| t.id == id && is_over(t)).await;
    assert_eq!(done.state, TransferState::Done, "{done:?}");
    s.shell("find a -name grande | wc -l; echo f$((3))m", "2\r\nf3m")
        .await;

    s.app.sessions.close(other).await;
    let closed = copy(here, Some(other), "a", "destino").await;
    assert!(matches!(closed, Err(FilesError::Session(_))));
}
