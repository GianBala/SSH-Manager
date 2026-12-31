#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{FakePrograms, Opened, Remote};

struct Setup {
    remote: Remote,
    programs: Arc<FakePrograms>,
    edits: Edits,
}

async fn setup() -> Setup {
    let remote = Remote::with(&[("/etc/", ""), ("/etc/app.conf", "a=1")]).await;
    remote.local.fill(&[("/edicoes/", "")]);
    let programs = Arc::new(FakePrograms::default());
    let edits = Edits::new(
        Arc::clone(&remote.sessions),
        Arc::clone(&remote.files),
        Arc::new(Arc::clone(&programs)),
        Arc::clone(&remote.world.user) as _,
        Path::new("/edicoes"),
    );
    Setup {
        remote,
        programs,
        edits,
    }
}

impl Setup {
    async fn open(&self) -> EditId {
        let opened = self
            .edits
            .open(self.remote.session, "/etc/app.conf", None)
            .await
            .unwrap();
        assert_eq!(opened.name, "app.conf");
        opened.id
    }

    fn save(&self, text: &str) {
        let copy = lock(&self.programs.opened).last().unwrap().clone();
        self.remote.local.fill(&[(&copy, text)]);
    }

    async fn noticed(&self) {
        for _ in 0..60 {
            if self
                .remote
                .world
                .user
                .edits()
                .last()
                .is_some_and(|e| e.changed)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("a mudança não foi percebida");
    }
}

#[tokio::test]
async fn offers_to_send_what_was_saved() {
    let setup = setup().await;
    let id = setup.open().await;
    setup.save("a=2");
    setup.noticed().await;
    let session = setup.remote.session;
    setup.edits.send(id, session, false).await.unwrap();
    let there = &setup.remote.there;
    assert_eq!(there.text("/etc/app.conf").as_deref(), Some("a=2"));
    assert!(!setup.remote.world.user.edits().last().unwrap().changed);

    // Nada pendente: a cópia some ao encerrar.
    setup.edits.close(id).await;
    assert_eq!(setup.remote.local.paths(), ["/edicoes"]);
}

#[tokio::test]
async fn does_not_erase_a_change_made_on_the_server() {
    let setup = setup().await;
    let id = setup.open().await;
    setup.save("minha");
    setup
        .remote
        .there
        .fill(&[("/etc/app.conf", "de outra pessoa")]);
    let session = setup.remote.session;
    let refused = setup.edits.send(id, session, false).await;
    assert!(matches!(refused, Err(EditError::ChangedOnServer)));
    setup.edits.send(id, session, true).await.unwrap();
    let there = &setup.remote.there;
    assert_eq!(there.text("/etc/app.conf").as_deref(), Some("minha"));
}

#[tokio::test]
async fn unsent_work_is_never_thrown_away() {
    let setup = setup().await;
    let id = setup.open().await;
    setup.save("trabalho");
    setup.noticed().await;
    // Abrir de novo mostra a mesma cópia, com a mudança.
    assert_eq!(setup.open().await, id);
    setup.edits.close(id).await;
    let copy = lock(&setup.programs.opened).last().unwrap().clone();
    assert_eq!(setup.remote.local.text(&copy).as_deref(), Some("trabalho"));
}

#[tokio::test]
async fn only_files_open() {
    let setup = setup().await;
    let folder = setup.edits.open(setup.remote.session, "/etc", None).await;
    assert!(matches!(folder, Err(EditError::NotAFile)));
}

#[tokio::test]
async fn never_runs_what_comes_from_the_server() {
    let setup = setup().await;
    let names = [
        "foto.png",
        "foto.png.bat",
        "notas",
        "app.desktop",
        "foto.png",
    ];
    for name in names {
        let path = format!("/etc/{name}");
        setup.remote.there.fill(&[(&path, "x")]);
        let chosen = (name == "notas").then(|| PathBuf::from("/bin/editor"));
        let session = setup.remote.session;
        setup.edits.open(session, &path, chosen).await.unwrap();
    }
    assert_eq!(
        *lock(&setup.programs.how),
        [
            Opened::ByDefault,
            Opened::AsText,
            Opened::With,
            Opened::AsText,
            Opened::ByDefault
        ]
    );
}

#[tokio::test]
async fn texts_have_a_lower_limit() {
    let setup = setup().await;
    let big = "x".repeat(usize::try_from(MAX_TEXT).unwrap() + 1);
    let there = &setup.remote.there;
    there.fill(&[("/etc/a.log", &big), ("/etc/a.png", &big)]);
    let session = setup.remote.session;
    let text = setup.edits.open(session, "/etc/a.log", None).await;
    assert!(matches!(text, Err(EditError::TooBig(MAX_TEXT))));
    setup.edits.open(session, "/etc/a.png", None).await.unwrap();
}

#[tokio::test]
async fn a_missing_program_leaves_no_copy_behind() {
    let setup = setup().await;
    setup.programs.missing.store(true, Ordering::Relaxed);
    let program = Some(PathBuf::from("/bin/sumiu"));
    let session = setup.remote.session;
    let opened = setup.edits.open(session, "/etc/app.conf", program).await;
    let missing = OpenFileError::ProgramMissing;
    assert!(matches!(opened, Err(EditError::Program(e)) if e == missing));
    assert_eq!(setup.remote.local.paths(), ["/edicoes"]);
}

#[tokio::test]
async fn a_file_bigger_than_the_server_said_is_not_opened() {
    let setup = setup().await;
    let there = &setup.remote.there;
    there.fill(&[(
        "/etc/a.log",
        &"x".repeat(usize::try_from(MAX_TEXT).unwrap() + 1),
    )]);
    lock(&there.claims).insert("/etc/a.log".into(), 10);
    let opened = setup
        .edits
        .open(setup.remote.session, "/etc/a.log", None)
        .await;
    assert!(matches!(opened, Err(EditError::TooBig(MAX_TEXT))));
    assert_eq!(setup.remote.local.paths(), ["/edicoes"]);
}

#[tokio::test]
async fn copies_are_marked_as_coming_from_a_server() {
    let setup = setup().await;
    let id = setup.open().await;
    let marked = || lock(&setup.remote.local.downloaded).clone();
    assert_eq!(marked(), ["/edicoes/1/app.conf"]);
    setup.save("a=2");
    let session = setup.remote.session;
    setup.edits.send(id, session, false).await.unwrap();
    assert!(lock(&setup.remote.there.downloaded).is_empty());
}

#[tokio::test]
async fn sweeps_only_what_has_nothing_to_send() {
    let setup = setup().await;
    let local = &setup.remote.local;
    // 1 está igual, 2 mudou, 3 foi enviada depois de mudar, e 4 é de uma versão sem registro.
    setup.open().await;
    let copies = || lock(&setup.programs.opened).clone();
    setup.open().await;
    setup.save("trabalho");
    let sent = setup.open().await;
    setup.save("enviado");
    let session = setup.remote.session;
    setup.edits.send(sent, session, true).await.unwrap();
    local.fill(&[("/edicoes/4/", ""), ("/edicoes/4/x", "")]);
    assert_eq!(copies().len(), 3);

    // Como em uma nova execução, que não sabe das edições abertas.
    lock(&setup.edits.open).clear();
    setup.edits.sweep().await;
    let left = [
        "/edicoes",
        "/edicoes/2",
        "/edicoes/2.estado",
        "/edicoes/2/app.conf",
        "/edicoes/4",
        "/edicoes/4/x",
    ];
    assert_eq!(local.paths(), left);
    assert_eq!(
        local.text("/edicoes/2/app.conf").as_deref(),
        Some("trabalho")
    );
}

#[test]
fn a_record_never_points_outside_its_folder() {
    let stamp = (3, Some(9));
    let read = |name: &str| read_record(&record_text(name, stamp));
    assert_eq!(read("a b.txt"), Some(("a b.txt".into(), stamp)));
    assert_eq!(
        read_record(&record_text("a", (3, None))),
        Some(("a".into(), (3, None)))
    );
    for bad in ["", "..", "../x", "a\\b"] {
        assert_eq!(read(bad), None, "{bad}");
    }
    assert_eq!(read_record("lixo"), None);
}

#[tokio::test]
async fn saving_while_it_is_sent_stays_pending() {
    let setup = setup().await;
    let id = setup.open().await;
    setup.save("a=2");
    setup.noticed().await;
    let release = Arc::new(tokio::sync::Notify::new());
    *lock(&setup.remote.there.finish_when) = Some(Arc::clone(&release));
    let send = setup.edits.send(id, setup.remote.session, false);
    let save = async {
        // O envio já leu a cópia e está esperando o servidor.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let before = setup.remote.world.user.edits().len();
        setup.save("a=33");
        while setup.remote.world.user.edits().len() == before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        release.notify_one();
    };
    let (sent, ()) = tokio::join!(send, save);
    sent.unwrap();
    let there = &setup.remote.there;
    assert_eq!(there.text("/etc/app.conf").as_deref(), Some("a=2"));
    assert!(setup.remote.world.user.edits().last().unwrap().changed);

    // O segundo envio leva o resto, e aí não há mais nada pendente.
    release.notify_one();
    let session = setup.remote.session;
    setup.edits.send(id, session, false).await.unwrap();
    assert_eq!(there.text("/etc/app.conf").as_deref(), Some("a=33"));
    assert!(!setup.remote.world.user.edits().last().unwrap().changed);
}
