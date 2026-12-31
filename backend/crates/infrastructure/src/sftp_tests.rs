#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use russh_sftp::protocol::{
    Attrs, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, Version,
};
use russh_sftp::server;

use super::*;

/// Servidor SFTP sem extensões, como os que não são o OpenSSH.
#[derive(Clone, Default)]
struct Server {
    files: Arc<Mutex<BTreeMap<String, String>>>,
    /// Recusa dar este nome a um arquivo.
    refused: Arc<Mutex<Vec<String>>>,
}

fn ok(id: u32) -> Result<Status, StatusCode> {
    Ok(Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    })
}

fn regular() -> FileAttributes {
    let mut attributes = FileAttributes::empty();
    attributes.set_regular(true);
    attributes
}

impl server::Handler for Server {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }
    async fn init(
        &mut self,
        _: u32,
        _: std::collections::HashMap<String, String>,
    ) -> Result<Version, StatusCode> {
        Ok(Version::new())
    }
    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, StatusCode> {
        let path = path.to_string();
        let path = if path == "." { "/".into() } else { path };
        Ok(Name {
            id,
            files: vec![russh_sftp::protocol::File::dummy(path)],
        })
    }
    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, StatusCode> {
        let known = self.files.lock().unwrap().contains_key(&path.to_string());
        let attrs = regular();
        known
            .then_some(Attrs { id, attrs })
            .ok_or(StatusCode::NoSuchFile)
    }
    async fn setstat(
        &mut self,
        id: u32,
        _: SftpString,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        ok(id)
    }
    async fn fsetstat(
        &mut self,
        id: u32,
        _: SftpHandle,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        ok(id)
    }
    async fn open(
        &mut self,
        id: u32,
        path: SftpString,
        _: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        let path = path.to_string();
        self.files
            .lock()
            .unwrap()
            .insert(path.clone(), String::new());
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }
    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        _: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let mut files = self.files.lock().unwrap();
        let file = files.get_mut(std::str::from_utf8(handle.as_bytes()).unwrap());
        file.ok_or(StatusCode::Failure)?
            .push_str(&String::from_utf8(data).unwrap());
        ok(id)
    }
    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        ok(id)
    }
    async fn remove(&mut self, id: u32, path: SftpString) -> Result<Status, StatusCode> {
        let removed = self.files.lock().unwrap().remove(&path.to_string());
        removed.ok_or(StatusCode::NoSuchFile)?;
        ok(id)
    }
    async fn rename(
        &mut self,
        id: u32,
        from: SftpString,
        to: SftpString,
    ) -> Result<Status, StatusCode> {
        let to = to.to_string();
        let mut files = self.files.lock().unwrap();
        if files.contains_key(&to) || self.refused.lock().unwrap().contains(&to) {
            return Err(StatusCode::Failure);
        }
        let text = files
            .remove(&from.to_string())
            .ok_or(StatusCode::NoSuchFile)?;
        files.insert(to, text);
        ok(id)
    }
}

impl Server {
    /// Abre os arquivos. A tarefa devolvida é a conexão: interrompê-la é uma queda.
    async fn connect(&self, leftovers: &Leftovers) -> (Sftp, tokio::task::JoinHandle<()>) {
        let (near, mut here) = tokio::io::duplex(64 * 1024);
        let (mut there, far) = tokio::io::duplex(64 * 1024);
        server::run(far, self.clone()).await;
        let connection = tokio::spawn(async move {
            let _ = tokio::io::copy_bidirectional(&mut here, &mut there).await;
        });
        let files = Sftp::new(near, leftovers.clone()).await.unwrap();
        (files, connection)
    }

    fn put(&self, path: &str, text: &str) {
        self.files.lock().unwrap().insert(path.into(), text.into());
    }

    fn content(&self) -> Vec<(String, String)> {
        let files = self.files.lock().unwrap();
        files.iter().map(|(p, t)| (p.clone(), t.clone())).collect()
    }
}

async fn send(files: &Sftp, path: &str, text: &str) -> Result<(), FileError> {
    let mut writer = files.write(path, &Attributes::default()).await?;
    writer.write(text.as_bytes()).await?;
    writer.finish().await
}

fn pair(path: &str, text: &str) -> (String, String) {
    (path.into(), text.into())
}

#[tokio::test]
async fn a_simple_server_also_replaces_files() {
    let server = Server::default();
    server.put("/a", "antigo");
    let (files, _connection) = server.connect(&Leftovers::default()).await;
    send(&files, "/a", "novo").await.unwrap();
    send(&files, "/b", "outro").await.unwrap();
    assert_eq!(server.content(), [pair("/a", "novo"), pair("/b", "outro")]);
}

#[tokio::test]
async fn a_refused_replacement_keeps_the_original() {
    let server = Server::default();
    server.put("/a", "antigo");
    server.refused.lock().unwrap().push("/a".into());
    let (files, _connection) = server.connect(&Leftovers::default()).await;
    let error = send(&files, "/a", "novo").await.unwrap_err().to_string();
    // Nem voltar ao nome antigo foi possível, e a mensagem diz onde o original está.
    let left = server.content();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].1, "antigo");
    assert!(error.contains(&left[0].0), "{error}");
}

#[tokio::test]
async fn what_a_drop_left_is_removed_on_the_next_connection() {
    let server = Server::default();
    server.put("/.ssh-manager-de-outro.parte", "não é nosso");
    let leftovers = Leftovers::default();
    let (files, connection) = server.connect(&leftovers).await;
    let mut writer = files.write("/a", &Attributes::default()).await.unwrap();
    writer.write(b"metade").await.unwrap();
    connection.abort();
    let _ = connection.await;
    writer.discard().await;
    assert_eq!(server.content().len(), 2);

    let (_files, _connection) = server.connect(&leftovers).await;
    for _ in 0..100 {
        if server.content().len() == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let kept = [pair("/.ssh-manager-de-outro.parte", "não é nosso")];
    assert_eq!(server.content(), kept);
    assert!(leftovers.take().is_empty());
}

#[tokio::test]
async fn an_interrupted_copy_is_remembered() {
    let server = Server::default();
    let leftovers = Leftovers::default();
    let (files, _connection) = server.connect(&leftovers).await;
    drop(files.write("/a", &Attributes::default()).await.unwrap());
    let left = leftovers.take();
    assert_eq!(left.len(), 1);
    assert_eq!(server.content(), [pair(&left[0], "")]);
}
