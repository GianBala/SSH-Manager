use sshm_domain::authorized_keys::{with_active, with_options};
use sshm_domain::key_limits::Access;

use super::*;

const LINE: &str = "ssh-ed25519 AAAAana ana";

#[derive(Default)]
struct Fake {
    protected: bool,
    ports_guessed: bool,
    keys: Mutex<Vec<String>>,
    tasks: Mutex<Vec<AdminTask>>,
    refuse: bool,
}

fn key(line: &str) -> AuthorizedKey {
    let entry = Entry::read(line);
    let options = entry.and_then(|e| e.key.options);
    AuthorizedKey {
        kind: "Ed25519".into(),
        fingerprint: line.into(),
        comment: String::new(),
        active: entry.is_some_and(|e| e.active),
        limits: KeyLimits::read(options),
        options: options.unwrap_or_default().into(),
        hardware: false,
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
            ports_guessed: self.ports_guessed,
            firewall: if self.ports_guessed {
                Firewall::Closed
            } else {
                Firewall::Unknown
            },
            passwords: None,
            password_exceptions: None,
            other_keys: vec![],
            on_blocked_public: false,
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
    fn incoming(&self, seen: &[u16]) -> Result<Vec<Incoming>, ServerError> {
        // Há alguém na porta verdadeira, que só o administrador conhece.
        let found = seen.contains(&2200).then(|| Incoming {
            id: ProcessId { pid: 1, started: 5 },
            address: "10.0.0.5".into(),
            user: None,
            sign_in: None,
            activity: None,
        });
        Ok(found.into_iter().collect())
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
    fn set_limits(&self, line: &str, options: &str) -> Result<(), ServerError> {
        let new = with_options(line, line, options).unwrap();
        self.change(|keys| {
            keys.iter_mut()
                .filter(|k| *k == line)
                .for_each(|k| *k = new.clone())
        })
    }
    fn set_active(&self, line: &str, active: bool) -> Result<(), ServerError> {
        let new = with_active(line, line, active).ok_or(ServerError::KeyChanged)?;
        self.change(|keys| {
            keys.iter_mut()
                .filter(|k| *k == line)
                .for_each(|k| *k = new.clone())
        })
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
            ports: vec![2200],
            firewall: Firewall::Open,
            passwords: Some(true),
            password_exceptions: Some(true),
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
    let [mine, gone, other, another] = [1, 2, 3, 4].map(|pid| ProcessId { pid, started: 5 });
    computer.end(&[mine]).unwrap();
    assert_eq!(computer.end(&[gone]), Err(ServerError::Gone));
    computer.end(&[gone, mine]).unwrap();
    assert!(lock(&fake.tasks).is_empty());
    // Várias de uma vez pedem uma permissão só.
    computer.end(&[mine, other, gone, another]).unwrap();
    let asked = AdminTask::End(vec![other, another]);
    assert_eq!(*lock(&fake.tasks), [asked]);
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
fn a_guessed_port_gives_way_to_the_real_one() {
    for ports_guessed in [true, false] {
        let (computer, _) = computer(Fake {
            ports_guessed,
            ..Fake::default()
        });
        assert_eq!(
            computer.overview().unwrap().status.ports_guessed,
            ports_guessed
        );
        computer.inspect().unwrap();
        let after = computer.overview().unwrap();
        let port = if ports_guessed { 2200 } else { 2222 };
        assert_eq!(after.status.ports, [port]);
        assert!(!after.status.ports_guessed);
        assert_eq!(after.status.firewall, Firewall::Open);
        let command = format!("ssh -p {port} ana@192.168.1.10");
        assert_eq!(after.entrances[0].command, command);
    }
}

#[test]
fn finds_who_is_at_the_port_the_administrator_saw() {
    let (computer, _) = computer(Fake {
        ports_guessed: true,
        ..Fake::default()
    });
    assert_eq!(computer.incoming().unwrap().len(), 0);
    computer.inspect().unwrap();
    assert_eq!(computer.incoming().unwrap().len(), 1);
}

#[test]
fn never_locks_the_user_out() {
    let (computer, fake) = computer(Fake::default());
    assert_eq!(computer.set_passwords(false), Err(ServerError::NoKey));
    // Uma chave com limites pode não servir para entrar.
    lock(&fake.keys).push(format!("from=\"10.0.0.5\" {LINE}"));
    assert_eq!(computer.set_passwords(false), Err(ServerError::NoKey));
    // Uma desativada, menos ainda.
    lock(&fake.keys).push(with_active(LINE, LINE, false).unwrap());
    assert_eq!(computer.set_passwords(false), Err(ServerError::NoKey));
    lock(&fake.keys).push(format!("no-port-forwarding {LINE}"));
    computer.set_passwords(false).unwrap();
    computer.set_passwords(true).unwrap();
    assert_eq!(lock(&fake.tasks).len(), 2);
}

#[test]
fn changes_the_limits_and_keeps_what_the_screen_does_not_show() {
    let (computer, fake) = computer(Fake::default());
    let line = format!("environment=\"A=1\",no-pty,pty {LINE}");
    lock(&fake.keys).push(line.clone());
    let limits = || KeyLimits {
        access: Access::ReadOnly,
        ..KeyLimits::default()
    };
    computer.set_limits(&line, limits()).unwrap();
    let new = format!("restrict,command=\"internal-sftp -R\",environment=\"A=1\" {LINE}");
    assert_eq!(lock(&fake.keys)[0], new);
    computer.set_active(&new, false).unwrap();
    assert!(!key(&lock(&fake.keys)[0]).active);
    let wrong = KeyLimits {
        from: vec!["casa".into()],
        ..KeyLimits::default()
    };
    let refused = computer.set_limits(&new, wrong);
    assert_eq!(refused, Err(LimitError::Origin("casa".into()).into()));
    let strange = computer.set_limits(&format!("no-pty {LINE}"), limits());
    assert_eq!(strange, Err(LimitError::NotUnderstood.into()));
    assert!(lock(&fake.tasks).is_empty());
}

#[test]
fn asks_an_administrator_to_change_protected_keys() {
    let (computer, fake) = computer(Fake {
        protected: true,
        ..Fake::default()
    });
    computer.set_limits(LINE, KeyLimits::default()).unwrap();
    computer.set_active(LINE, false).unwrap();
    let (line, options) = (LINE.to_owned(), String::new());
    let expected = [
        AdminTask::SetLimits {
            line: line.clone(),
            options,
        },
        AdminTask::SetActive {
            line,
            active: false,
        },
    ];
    assert_eq!(*lock(&fake.tasks), expected);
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

#[test]
fn shows_the_exceptions_the_administrator_saw() {
    let (computer, _) = computer(Fake::default());
    let exceptions = || computer.overview().unwrap().status.password_exceptions;
    assert_eq!(exceptions(), None);
    computer.inspect().unwrap();
    assert_eq!(exceptions(), Some(true));
}

#[test]
fn public_networks_need_an_administrator() {
    let (computer, fake) = computer(Fake::default());
    computer.allow_public(true).unwrap();
    assert_eq!(*lock(&fake.tasks), [AdminTask::AllowPublic(true)]);
}
