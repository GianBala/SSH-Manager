#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{FakeEditor, Remote};

struct Setup {
    remote: Remote,
    editor: Arc<FakeEditor>,
    edits: Edits,
}

async fn setup() -> Setup {
    let remote = Remote::with(&[("/etc/", ""), ("/etc/app.conf", "a=1")]).await;
    remote.local.fill(&[("/edicoes/", "")]);
    let editor = Arc::new(FakeEditor::default());
    let edits = Edits::new(
        Arc::clone(&remote.sessions),
        Arc::clone(&remote.files),
        Arc::new(Arc::clone(&editor)),
        Arc::clone(&remote.world.user) as _,
        Path::new("/edicoes"),
    );
    Setup {
        remote,
        editor,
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
        let copy = lock(&self.editor.opened).last().unwrap().clone();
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
    let copy = lock(&setup.editor.opened).last().unwrap().clone();
    assert_eq!(setup.remote.local.text(&copy).as_deref(), Some("trabalho"));
}

#[tokio::test]
async fn only_files_open() {
    let setup = setup().await;
    let folder = setup.edits.open(setup.remote.session, "/etc", None).await;
    assert!(matches!(folder, Err(EditError::NotAFile)));
}
