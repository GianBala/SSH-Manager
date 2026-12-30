#![allow(clippy::unwrap_used)]

use super::*;
use crate::fakes::Remote;

#[derive(Default)]
struct Results {
    found: Mutex<Vec<String>>,
    seen: Mutex<Seen>,
    end: watch::Sender<Option<SearchEnd>>,
}

impl SearchSink for Results {
    fn found(&self, found: Vec<Found>, seen: Seen) {
        let paths = found
            .into_iter()
            .map(|f| format!("{}/{}", f.folder.trim_end_matches('/'), f.entry.name));
        lock(&self.found).extend(paths);
        *lock(&self.seen) = seen;
    }
    fn ended(&self, end: SearchEnd) {
        self.end.send_replace(Some(end));
    }
}

impl Results {
    async fn wait(&self) -> SearchEnd {
        let mut end = self.end.subscribe();
        let end = tokio::time::timeout(Duration::from_secs(5), end.wait_for(Option::is_some));
        end.await.unwrap().unwrap().clone().unwrap()
    }
    fn paths(&self) -> Vec<String> {
        let mut found = lock(&self.found).clone();
        found.sort();
        found
    }
}

fn request(remote: &Remote, folder: &str, query: &str) -> SearchRequest {
    SearchRequest {
        place: Some(remote.session),
        folder: folder.into(),
        query: NameQuery::new(query).unwrap(),
        hidden: true,
    }
}

async fn search(remote: &Remote, request: SearchRequest) -> (Arc<Results>, SearchEnd) {
    let results = Arc::new(Results::default());
    let searches = Searches::new(Arc::clone(&remote.files));
    searches.start(request, results.clone()).await.unwrap();
    let end = results.wait().await;
    assert!(lock(&searches.running).is_empty());
    (results, end)
}

#[tokio::test]
async fn finds_files_and_folders_below() {
    let remote = Remote::with(&[
        ("/srv/", ""),
        ("/srv/logs/", ""),
        ("/srv/logs/app.log", ""),
        ("/srv/a/", ""),
        ("/srv/a/b/", ""),
        ("/srv/a/b/velho.log", ""),
        ("/fora.log", ""),
    ])
    .await;
    let (results, end) = search(&remote, request(&remote, "/srv", "log")).await;
    assert_eq!(end, SearchEnd::Complete);
    assert_eq!(
        results.paths(),
        ["/srv/a/b/velho.log", "/srv/logs", "/srv/logs/app.log"]
    );
    assert_eq!(
        *lock(&results.seen),
        Seen {
            folders: 4,
            unread: 0
        }
    );
}

#[tokio::test]
async fn links_do_not_make_it_go_in_circles() {
    let remote = Remote::with(&[("/a/", ""), ("/a/volta", "->/a"), ("/a/x", "")]).await;
    let (results, end) = search(&remote, request(&remote, "/a", "volta")).await;
    assert_eq!(end, SearchEnd::Complete);
    // O link em si é um resultado, mas ninguém entra nele.
    assert_eq!(results.paths(), ["/a/volta"]);
}

#[tokio::test]
async fn unreadable_and_virtual_folders_are_left_out() {
    let remote = Remote::with(&[
        ("/proc/", ""),
        ("/proc/x", ""),
        ("/secreta/", ""),
        ("/secreta/x", ""),
        ("/x", ""),
    ])
    .await;
    remote.there.deny("/secreta");
    let (results, end) = search(&remote, request(&remote, "/", "x")).await;
    assert_eq!(end, SearchEnd::Complete);
    assert_eq!(results.paths(), ["/x"]);
    assert_eq!(lock(&results.seen).unread, 1);
    // Quem abre uma dessas pastas de propósito pode buscar nela.
    let (results, _) = search(&remote, request(&remote, "/proc", "x")).await;
    assert_eq!(results.paths(), ["/proc/x"]);
}

#[tokio::test]
async fn stops_at_the_limit() {
    let names: Vec<_> = (0..MAX_FOUND + 5).map(|n| format!("/d/{n}")).collect();
    let mut entries: Vec<_> = names.iter().map(|n| (n.as_str(), "")).collect();
    entries.push(("/d/", ""));
    let remote = Remote::with(&entries).await;
    let (results, end) = search(&remote, request(&remote, "/d", "*")).await;
    assert_eq!(end, SearchEnd::Limited);
    assert_eq!(results.paths().len(), MAX_FOUND);
    let remote = Remote::with(&entries[5..]).await;
    let (_, end) = search(&remote, request(&remote, "/d", "*")).await;
    assert_eq!(end, SearchEnd::Complete);
}

#[tokio::test]
async fn can_be_cancelled() {
    let remote = Remote::with(&[("/a/", ""), ("/a/x", "")]).await;
    remote.there.slow.store(true, Ordering::Relaxed);
    let searches = Searches::new(Arc::clone(&remote.files));
    let results = Arc::new(Results::default());
    let id = searches
        .start(request(&remote, "/a", "x"), results.clone())
        .await
        .unwrap();
    searches.cancel(id);
    assert_eq!(results.wait().await, SearchEnd::Cancelled);
    searches.cancel(id);
}
