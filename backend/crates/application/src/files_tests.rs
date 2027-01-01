#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::{MemoryFiles, Remote};

fn names(listing: &Listing) -> Vec<&str> {
    listing.entries.iter().map(|e| e.name.as_str()).collect()
}

#[tokio::test]
async fn lists_both_sides() {
    let remote = Remote::with(&[("/casa/", ""), ("/casa/notas", "oi"), ("/casa/sub/", "")]).await;
    remote.local.fill(&[("/casa/", ""), ("/casa/aqui", "")]);
    let there = remote.files.list(Some(remote.session), None).await.unwrap();
    assert_eq!(there.path, "/casa");
    assert_eq!(there.parent.as_deref(), Some("/"));
    assert_eq!(names(&there), ["notas", "sub"]);
    let here = remote.files.list(None, Some("~")).await.unwrap();
    assert_eq!(names(&here), ["aqui"]);
}

#[tokio::test]
async fn starts_where_the_user_wants_or_at_home() {
    let remote = Remote::with(&[("/casa/", ""), ("/site/", ""), ("/arquivo", "oi")]).await;
    let start = async |folder| {
        let (listing, fallback) = remote.files.start(remote.session, folder).await.unwrap();
        (listing.path, fallback)
    };
    assert_eq!(start("/site").await, ("/site".to_owned(), false));
    assert_eq!(start("").await, ("/casa".to_owned(), false));
    // Apagada, ou trocada por um arquivo.
    for gone in ["/antiga", "/arquivo"] {
        assert_eq!(start(gone).await, ("/casa".to_owned(), true));
    }
}

#[tokio::test]
async fn single_channel_servers_get_another_connection() {
    let remote = Remote::one_channel(&[("/casa/", "")]).await;
    let listed = remote.files.list(Some(remote.session), None).await;
    assert_eq!(listed.unwrap().path, "/casa");
    assert_eq!(remote.world.logins(), 2);
    // A segunda conexão é reaproveitada.
    remote.files.list(Some(remote.session), None).await.unwrap();
    assert_eq!(remote.world.logins(), 2);
}

#[tokio::test]
async fn closed_session_has_no_files() {
    let remote = Remote::with(&[("/casa/", "")]).await;
    remote.sessions.close(remote.session).await;
    let error = remote.files.list(Some(remote.session), None).await;
    assert!(matches!(error, Err(FilesError::Session(_))));
}

#[tokio::test]
async fn creates_renames_and_moves() {
    let remote = Remote::with(&[("/a/", ""), ("/a/x", "1"), ("/b/", "")]).await;
    let (files, session) = (&remote.files, remote.session);
    files.create_folder(session, "/a", "nova").await.unwrap();
    files.rename(session, "/a/x", "y").await.unwrap();
    files
        .move_to(session, &["/a/y".into(), "/a/nova".into()], "/b")
        .await
        .unwrap();
    assert_eq!(remote.there.paths(), ["/a", "/b", "/b/nova", "/b/y"]);

    let bad = files.create_folder(session, "/a", "../fora").await;
    assert!(matches!(bad, Err(FilesError::Name(_))));
    let inside = files.move_to(session, &["/b".into()], "/b/nova").await;
    assert!(matches!(inside, Err(FilesError::IntoItself)));
}

#[tokio::test]
async fn deleting_does_not_follow_links() {
    let remote = Remote::with(&[
        ("/lixo/", ""),
        ("/lixo/a/", ""),
        ("/lixo/a/b/", ""),
        ("/lixo/a/b/c", "1"),
        ("/lixo/atalho", "->/importante"),
        ("/importante/", ""),
        ("/importante/dados", "não apagar"),
    ])
    .await;
    remote
        .files
        .delete(remote.session, &["/lixo".into()])
        .await
        .unwrap();
    assert_eq!(remote.there.paths(), ["/importante", "/importante/dados"]);
}

#[tokio::test]
async fn failure_names_the_file() {
    let remote = Remote::with(&[("/a/", ""), ("/a/preso", "1")]).await;
    remote.there.deny("/a/preso");
    let error = remote.files.delete(remote.session, &["/a".into()]).await;
    assert_eq!(error.unwrap_err().to_string(), "“preso”: sem permissão");
    assert_eq!(remote.there.paths(), ["/a", "/a/preso"]);
}

#[tokio::test]
async fn recursive_mode_keeps_files_non_executable() {
    let remote = Remote::with(&[
        ("/site/", ""),
        ("/site/index", "x"),
        ("/site/script", "x"),
        ("/site/fora", "->/senhas"),
        ("/senhas", "x"),
    ])
    .await;
    remote.there.set("/site/index", 0o600);
    remote.there.set("/site/script", 0o700);
    remote.there.set("/senhas", 0o600);
    remote
        .files
        .set_mode(remote.session, &["/site".into()], 0o755, true)
        .await
        .unwrap();
    let mode = |path: &str| MemoryFiles::mode_of(&remote.there, path);
    assert_eq!(mode("/site"), Some(0o755));
    assert_eq!(mode("/site/index"), Some(0o644));
    assert_eq!(mode("/site/script"), Some(0o744));
    assert_eq!(mode("/senhas"), Some(0o600));
}
