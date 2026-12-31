use super::*;

const LINE: &str = "ssh-ed25519 AAAAana ana";

#[derive(Default)]
struct Fake {
    protected: bool,
    keys: Mutex<Vec<String>>,
    tasks: Mutex<Vec<AdminTask>>,
    refuse: bool,
}

fn key(line: &str) -> AuthorizedKey {
    AuthorizedKey {
        kind: "Ed25519".into(),
        fingerprint: line.into(),
        comment: String::new(),
        limited: line.starts_with("from="),
        line: line.into(),
    }
}

impl Fake {
    fn change(&self, change: impl Fn(&mut Vec<String>)) -> Result<(), ServerError> {
        if self.protected {
            return Err(ServerError::Protected);
        }
        change(&mut lock(&self.keys));
        Ok(())
    }
}

impl LocalServer for Fake {
    fn status(&self) -> Result<ServerStatus, ServerError> {
        Ok(ServerStatus {
            manageable: true,
            installed: true,
            running: true,
            automatic: true,
            ports: vec![2222],
            firewall: Firewall::Unknown,
            passwords: None,
            keys_protected: self.protected,
        })
    }
    fn addresses(&self) -> Vec<Address> {
        Address::new("Ethernet", [192, 168, 1, 10].into())
            .into_iter()
            .collect()
    }
    fn user(&self) -> String {
        "ana".into()
    }
    fn incoming(&self) -> Result<Vec<Incoming>, ServerError> {
        Ok(vec![])
    }
    fn end(&self, id: ProcessId) -> Result<(), ServerError> {
        match id.pid {
            1 => Ok(()),
            2 => Err(ServerError::Gone),
            _ => Err(ServerError::Protected),
        }
    }
    fn keys(&self) -> Result<Vec<AuthorizedKey>, ServerError> {
        Ok(lock(&self.keys).iter().map(|l| key(l)).collect())
    }
    fn authorize(&self, line: &str) -> Result<(), ServerError> {
        self.change(|keys| keys.push(line.into()))
    }
    fn revoke(&self, line: &str) -> Result<(), ServerError> {
        self.change(|keys| keys.retain(|k| k != line))
    }
    fn read_public(&self, path: &Path) -> Result<String, ServerError> {
        Ok(format!("{}\n", path.display()))
    }
}

impl Administrator for Fake {
    fn perform(&self, task: AdminTask) -> Result<Inspection, ServerError> {
        if self.refuse {
            return Err(ServerError::Cancelled);
        }
        lock(&self.tasks).push(task);
        Ok(Inspection {
            firewall: Firewall::Open,
            passwords: Some(true),
            keys: self.protected.then(|| vec![key(LINE)]),
        })
    }
}

fn computer(fake: Fake) -> (ThisComputer, Arc<Fake>) {
    let fake = Arc::new(fake);
    (ThisComputer::new(fake.clone(), fake.clone()), fake)
}

#[test]
fn asks_for_permission_only_when_needed() {
    let (computer, fake) = computer(Fake::default());
    computer.authorize(&format!(" {LINE}\n")).unwrap();
    assert_eq!(computer.overview().unwrap().keys, Some(Ok(vec![key(LINE)])));
    computer.revoke(LINE).unwrap();
    computer.end(ProcessId { pid: 1, started: 5 }).unwrap();
    let gone = computer.end(ProcessId { pid: 2, started: 5 });
    assert_eq!(gone, Err(ServerError::Gone));
    assert!(lock(&fake.tasks).is_empty());
    let other = ProcessId { pid: 3, started: 5 };
    computer.end(other).unwrap();
    assert_eq!(*lock(&fake.tasks), [AdminTask::End(other)]);
}

#[test]
fn shows_what_the_administrator_saw() {
    let (computer, _) = computer(Fake {
        protected: true,
        ..Fake::default()
    });
    let before = computer.overview().unwrap();
    assert_eq!((before.keys, before.status.passwords), (None, None));
    assert_eq!(before.status.firewall, Firewall::Unknown);
    assert_eq!(before.entrances[0].command, "ssh -p 2222 ana@192.168.1.10");
    computer.inspect().unwrap();
    let after = computer.overview().unwrap();
    assert_eq!(after.keys, Some(Ok(vec![key(LINE)])));
    assert_eq!(after.status.passwords, Some(true));
    assert_eq!(after.status.firewall, Firewall::Open);
}

#[test]
fn never_locks_the_user_out() {
    let (computer, fake) = computer(Fake::default());
    assert_eq!(computer.set_passwords(false), Err(ServerError::NoKey));
    // Uma chave com limites pode não servir para entrar.
    lock(&fake.keys).push(format!("from=\"10.0.0.5\" {LINE}"));
    assert_eq!(computer.set_passwords(false), Err(ServerError::NoKey));
    lock(&fake.keys).push(LINE.into());
    computer.set_passwords(false).unwrap();
    computer.set_passwords(true).unwrap();
    assert_eq!(lock(&fake.tasks).len(), 2);
}

#[test]
fn reads_only_public_keys_from_files() {
    let (computer, _) = computer(Fake::default());
    assert_eq!(computer.read_public(Path::new(LINE)).unwrap(), LINE);
    let secret = computer.read_public(Path::new("PRIVATE KEY"));
    assert_eq!(secret, Err(PublicLineError::Private.into()));
}

#[test]
fn a_refused_permission_changes_nothing() {
    let (computer, _) = computer(Fake {
        protected: true,
        refuse: true,
        ..Fake::default()
    });
    assert_eq!(computer.turn_on(), Err(ServerError::Cancelled));
    assert_eq!(computer.authorize(LINE), Err(ServerError::Cancelled.into()));
    assert_eq!(
        computer.authorize("oi"),
        Err(PublicLineError::NotAKey.into())
    );
    assert_eq!(computer.overview().unwrap().keys, None);
}
