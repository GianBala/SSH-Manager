#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{MemoryFiles, Remote, draft};
use crate::ports::{HostRepository, ServerKeyStore};

enum Direction {
    Upload,
    Download,
}

fn request(remote: &Remote, direction: Direction, sources: &[&str], folder: &str) -> Request {
    let (from, to) = match direction {
        Direction::Upload => (None, Some(remote.session)),
        Direction::Download => (Some(remote.session), None),
    };
    Request {
        from,
        to,
        sources: sources.iter().map(|s| (*s).to_owned()).collect(),
        folder: folder.into(),
        on_conflict: OnConflict::Replace,
    }
}

async fn wait(
    remote: &Remote,
    id: TransferId,
    until: impl Fn(&TransferStatus) -> bool,
) -> TransferStatus {
    for _ in 0..500 {
        let last = remote
            .world
            .user
            .transfers()
            .into_iter()
            .rfind(|s| s.id == id);
        if let Some(status) = last.filter(|s| until(s)) {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("a transferência não chegou ao estado esperado");
}

fn over(status: &TransferStatus) -> bool {
    !matches!(
        status.state,
        TransferState::Preparing | TransferState::Running
    )
}

async fn run(remote: &Remote, request: Request) -> TransferStatus {
    let id = remote.transfers.start(request).await.unwrap();
    wait(remote, id, over).await
}

#[tokio::test]
async fn sends_folders_with_everything_inside() {
    let remote = Remote::with(&[("/srv/", "")]).await;
    remote.local.fill(&[
        ("/site/", ""),
        ("/site/index", "olá"),
        ("/site/img/", ""),
        ("/site/img/a", "123"),
        ("/site/atalho", "->/site/index"),
        ("/site/volta", "->/site"),
    ]);
    let status = run(
        &remote,
        request(&remote, Direction::Upload, &["/site"], "/srv"),
    )
    .await;
    assert_eq!(status.state, TransferState::Done, "{status:?}");
    assert_eq!((status.done_files, status.total_files), (3, 3));
    assert_eq!(status.done_bytes, status.total_bytes);
    // O link que volta para a própria pasta não é seguido.
    assert_eq!(status.skipped, 1);
    assert_eq!(remote.there.text("/srv/site/img/a").as_deref(), Some("123"));
    assert_eq!(
        remote.there.text("/srv/site/atalho").as_deref(),
        Some("olá")
    );
}

#[tokio::test]
async fn asks_before_and_obeys_the_choice() {
    let remote = Remote::with(&[("/srv/", ""), ("/srv/a", "antigo")]).await;
    remote.local.fill(&[("/a", "novo"), ("/b", "novo")]);
    let mut wanted = request(&remote, Direction::Upload, &["/a", "/b"], "/srv");
    assert_eq!(remote.transfers.conflicts(&wanted).await.unwrap(), ["a"]);

    wanted.on_conflict = OnConflict::Skip;
    run(&remote, wanted.clone()).await;
    assert_eq!(remote.there.text("/srv/a").as_deref(), Some("antigo"));

    wanted.sources.pop();
    wanted.on_conflict = OnConflict::KeepBoth;
    run(&remote, wanted.clone()).await;
    assert_eq!(remote.there.text("/srv/a").as_deref(), Some("antigo"));
    assert_eq!(remote.there.text("/srv/a (2)").as_deref(), Some("novo"));

    wanted.on_conflict = OnConflict::Replace;
    run(&remote, wanted).await;
    assert_eq!(remote.there.text("/srv/a").as_deref(), Some("novo"));
}

#[tokio::test]
async fn names_that_would_collide_here_are_kept_apart() {
    let mut local = MemoryFiles::default();
    local.ignores_case = true;
    local.fill(&[("/casa/", "")]);
    let there = [
        ("/p/", ""),
        ("/p/Makefile", "1"),
        ("/p/makefile", "2"),
        ("/p/x:y", "3"),
        ("/p/x_y", "4"),
    ];
    let remote = Remote::between(&there, local, false).await;
    let status = run(
        &remote,
        request(&remote, Direction::Download, &["/p"], "/casa"),
    )
    .await;
    assert_eq!(status.done_files, 4);
    assert_eq!(remote.local.paths().len(), 6, "{:?}", remote.local.paths());
}

#[tokio::test]
async fn one_bad_file_does_not_stop_the_others() {
    let remote = Remote::with(&[("/p/", ""), ("/p/a", "1"), ("/p/b", "2")]).await;
    remote.local.fill(&[("/casa/", "")]);
    remote.there.deny("/p/a");
    let status = run(
        &remote,
        request(&remote, Direction::Download, &["/p"], "/casa"),
    )
    .await;
    assert_eq!(status.state, TransferState::Failed);
    assert_eq!((status.done_files, status.failed_files), (1, 1));
    assert_eq!(status.error.as_deref(), Some("“a”: sem permissão"));
    assert_eq!(remote.local.text("/casa/p/b").as_deref(), Some("2"));
}

#[tokio::test]
async fn cancelling_leaves_nothing_behind() {
    let remote = Remote::with(&[("/a", "1")]).await;
    remote.local.fill(&[("/casa/", "")]);
    remote.there.stuck.store(true, Ordering::Relaxed);
    let wanted = request(&remote, Direction::Download, &["/a"], "/casa");
    let id = remote.transfers.start(wanted).await.unwrap();
    wait(&remote, id, |s| s.state == TransferState::Running).await;
    remote.transfers.cancel(id);
    let status = wait(&remote, id, over).await;
    assert_eq!(status.state, TransferState::Cancelled);
    assert_eq!(status.error, None);
    assert_eq!(remote.local.paths(), ["/casa"]);
}

#[test]
fn base_names_of_both_systems() {
    assert_eq!(base_name(r"C:\pasta\notas.txt"), "notas.txt");
    assert_eq!(base_name("/a/b/"), "b");
    assert_eq!(base_name(r"/a/com\barra"), r"com\barra");
}

#[tokio::test]
async fn only_downloads_are_marked() {
    let remote = Remote::with(&[("/a", "1")]).await;
    remote.local.fill(&[("/casa/", ""), ("/casa/b", "2")]);
    run(
        &remote,
        request(&remote, Direction::Download, &["/a"], "/casa"),
    )
    .await;
    run(
        &remote,
        request(&remote, Direction::Upload, &["/casa/b"], "/"),
    )
    .await;
    assert_eq!(*lock(&remote.local.downloaded), ["/casa/a"]);
    assert!(lock(&remote.there.downloaded).is_empty());
}

/// Envia `/fotos` para onde já existe outra, com uma falha no meio, e repete.
async fn retried(on_conflict: OnConflict) -> Remote {
    let remote = Remote::with(&[
        ("/srv/", ""),
        ("/srv/fotos/", ""),
        ("/srv/fotos/a", "antiga"),
    ])
    .await;
    remote
        .local
        .fill(&[("/fotos/", ""), ("/fotos/a", "nova"), ("/fotos/b", "nova")]);
    remote.local.deny("/fotos/b");
    let mut wanted = request(&remote, Direction::Upload, &["/fotos"], "/srv");
    wanted.on_conflict = on_conflict;
    let failed = run(&remote, wanted).await;
    lock(&remote.local.denied).clear();
    if failed.state == TransferState::Failed {
        let again = remote
            .transfers
            .retry(failed.id, None, Some(remote.session))
            .await;
        let status = wait(&remote, again.unwrap(), over).await;
        assert_eq!(status.state, TransferState::Done);
        // Uma vez só.
        let again = remote
            .transfers
            .retry(failed.id, None, Some(remote.session))
            .await;
        assert!(matches!(again, Err(FilesError::CannotRetry)));
    }
    remote
}

#[tokio::test]
async fn retrying_continues_in_the_copy_it_made() {
    let remote = retried(OnConflict::KeepBoth).await;
    let there = &remote.there;
    assert_eq!(there.text("/srv/fotos/a").as_deref(), Some("antiga"));
    assert_eq!(there.text("/srv/fotos/b"), None);
    assert_eq!(there.text("/srv/fotos (2)/a").as_deref(), Some("nova"));
    assert_eq!(there.text("/srv/fotos (2)/b").as_deref(), Some("nova"));
    assert_eq!(there.paths().len(), 6, "{:?}", there.paths());
}

#[tokio::test]
async fn retrying_a_replacement_replaces() {
    let there = retried(OnConflict::Replace).await.there;
    assert_eq!(there.text("/srv/fotos/a").as_deref(), Some("nova"));
    assert_eq!(there.text("/srv/fotos/b").as_deref(), Some("nova"));
}

#[tokio::test]
async fn retrying_still_skips_what_was_there() {
    let remote = Remote::with(&[("/srv/", ""), ("/srv/a", "antigo")]).await;
    remote.local.fill(&[
        ("/a", "novo"),
        ("/b/", ""),
        ("/b/c", "novo"),
        ("/d", "novo"),
    ]);
    remote.local.deny("/b/c");
    remote.local.deny("/d");
    let mut wanted = request(&remote, Direction::Upload, &["/a", "/b", "/d"], "/srv");
    wanted.on_conflict = OnConflict::Skip;
    let failed = run(&remote, wanted).await;
    lock(&remote.local.denied).clear();
    // Enquanto isso, alguém criou um arquivo com o nome do que falhou.
    remote.there.fill(&[("/srv/d", "de outra pessoa")]);
    let again = remote
        .transfers
        .retry(failed.id, None, Some(remote.session))
        .await;
    wait(&remote, again.unwrap(), over).await;
    let text = |path: &str| remote.there.text(path).unwrap();
    assert_eq!(text("/srv/a"), "antigo");
    assert_eq!(text("/srv/b/c"), "novo");
    assert_eq!(text("/srv/d"), "de outra pessoa");
}

#[tokio::test]
async fn only_failed_transfers_can_be_retried() {
    let remote = Remote::with(&[("/a", "1")]).await;
    remote.local.fill(&[("/casa/", "")]);
    let done = run(
        &remote,
        request(&remote, Direction::Download, &["/a"], "/casa"),
    )
    .await;
    let again = remote
        .transfers
        .retry(done.id, Some(remote.session), None)
        .await;
    assert!(matches!(again, Err(FilesError::CannotRetry)));
}

/// Outro servidor, com uma sessão só para os arquivos.
async fn second(
    remote: &Remote,
    address: &str,
    there: &[(&str, &str)],
) -> (Place, Arc<MemoryFiles>) {
    let files = Arc::new(MemoryFiles::default());
    files.fill(there);
    let world = &remote.world;
    lock(&world.server.elsewhere).insert(address.into(), Arc::clone(&files));
    let host = world.hosts.insert(&draft(address)).unwrap();
    let endpoint = host.target().unwrap().endpoint().clone();
    let key = lock(&world.server.key).clone();
    world.server_keys.trust(&endpoint, &key).unwrap();
    world.save_password_of(&host.id, "certa");
    let session = remote.sessions.open_files(&host.id).await.unwrap();
    (Some(session), files)
}

fn between(from: Place, to: Place, source: &str, folder: &str) -> Request {
    Request {
        from,
        to,
        sources: vec![source.into()],
        folder: folder.into(),
        on_conflict: OnConflict::Replace,
    }
}

#[tokio::test]
async fn copies_from_one_server_to_another() {
    let remote = Remote::with(&[("/srv/", "")]).await;
    let site = [
        ("/site/", ""),
        ("/site/a", "1"),
        ("/site/b/", ""),
        ("/site/b/c", "2"),
    ];
    let (other, there) = second(&remote, "outro", &site).await;
    let wanted = between(other, Some(remote.session), "/site", "/srv");
    there.deny("/site/a");
    let failed = run(&remote, wanted).await;
    assert_eq!((failed.done_files, failed.failed_files), (1, 1));
    assert_eq!(remote.there.text("/srv/site/b/c").as_deref(), Some("2"));
    // Nada fica neste computador, nem é marcado como vindo da internet.
    assert!(remote.local.paths().is_empty());
    assert!(lock(&remote.there.downloaded).is_empty());

    lock(&there.denied).clear();
    let retry = |from, to| remote.transfers.retry(failed.id, from, to);
    let swapped = retry(Some(remote.session), other).await;
    assert!(matches!(swapped, Err(FilesError::CannotRetry)));
    let again = retry(other, Some(remote.session)).await.unwrap();
    assert_eq!(wait(&remote, again, over).await.state, TransferState::Done);
    assert_eq!(remote.there.text("/srv/site/a").as_deref(), Some("1"));
}

#[tokio::test]
async fn nothing_is_copied_onto_itself() {
    let remote = Remote::with(&[("/a/", ""), ("/a/b/", ""), ("/ab/", "")]).await;
    // Outro cadastro do mesmo servidor, com outra grafia do endereço.
    let host = remote.world.hosts.insert(&draft("SERVIDOR")).unwrap().id;
    remote.world.save_password_of(&host, "certa");
    let other = Some(remote.sessions.open_files(&host).await.unwrap());
    let here = Some(remote.session);
    let start = async |source: &str, folder: &str| {
        remote
            .transfers
            .conflicts(&between(here, other, source, folder))
            .await
    };
    assert!(matches!(
        start("/a", "/a").await,
        Err(FilesError::IntoItself)
    ));
    assert!(matches!(
        start("/a", "/a/b").await,
        Err(FilesError::IntoItself)
    ));
    assert!(matches!(start("/a", "/").await, Err(FilesError::SamePlace)));
    assert!(matches!(
        start("/a/b", "/a").await,
        Err(FilesError::SamePlace)
    ));
    assert!(start("/a", "/ab").await.unwrap().is_empty());
}

/// O mesmo servidor por um endereço que não se reconhece: a cópia de uma pasta para dentro dela
/// precisa ter fim.
#[tokio::test]
async fn a_folder_copied_into_itself_ends() {
    let remote = Remote::with(&[("/a/", ""), ("/a/x", "1"), ("/a/b/", "")]).await;
    let (other, _) = second(&remote, "apelido", &[]).await;
    lock(&remote.world.server.elsewhere).insert("apelido".into(), Arc::clone(&remote.there));
    let host = remote.sessions.host(other.unwrap()).unwrap();
    let other = Some(remote.sessions.open_files(&host).await.unwrap());
    let done = run(&remote, between(Some(remote.session), other, "/a", "/a/b")).await;
    assert_eq!(done.state, TransferState::Done);
    assert_eq!(
        remote.there.paths(),
        ["/a", "/a/b", "/a/b/a", "/a/b/a/b", "/a/b/a/x", "/a/x"]
    );
}

#[tokio::test]
async fn a_folder_that_cannot_be_created_counts_once() {
    let remote = Remote::with(&[("/srv/", ""), ("/srv/p/", ""), ("/srv/p/d", "um arquivo")]).await;
    remote.local.fill(&[
        ("/p/", ""),
        ("/p/a", "1"),
        ("/p/d/", ""),
        ("/p/d/b", "22"),
        ("/p/d/e/", ""),
        ("/p/d/e/c", "333"),
    ]);
    let status = run(
        &remote,
        request(&remote, Direction::Upload, &["/p"], "/srv"),
    )
    .await;
    assert_eq!((status.done_files, status.total_files), (1, 1));
    assert_eq!((status.failed_files, status.total_bytes), (1, 1));
    assert_eq!(remote.there.text("/srv/p/d").as_deref(), Some("um arquivo"));
}
