#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{MemoryFiles, Remote};

fn request(remote: &Remote, direction: Direction, sources: &[&str], folder: &str) -> Request {
    Request {
        session: remote.session,
        direction,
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
        let again = remote.transfers.retry(failed.id, remote.session).await;
        let status = wait(&remote, again.unwrap(), over).await;
        assert_eq!(status.state, TransferState::Done);
        // Uma vez só.
        let again = remote.transfers.retry(failed.id, remote.session).await;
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
    let again = remote.transfers.retry(failed.id, remote.session).await;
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
    let again = remote.transfers.retry(done.id, remote.session).await;
    assert!(matches!(again, Err(FilesError::CannotRetry)));
}
