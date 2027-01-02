#![allow(clippy::unwrap_used)]

use super::*;

struct Folder {
    dir: tempfile::TempDir,
    keys: SshDirectory,
}

fn folder() -> Folder {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_path_buf();
    Folder {
        keys: SshDirectory::new(home.join(".ssh"), home),
        dir,
    }
}

fn name(text: &str) -> KeyName {
    KeyName::new(text).unwrap()
}

impl Folder {
    fn file(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }
    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.file(path)).unwrap()
    }
    fn write(&self, path: &str, text: &str) {
        std::fs::create_dir_all(self.file(path).parent().unwrap()).unwrap();
        std::fs::write(self.file(path), text).unwrap();
    }
}

#[test]
fn generates_a_protected_pair_in_openssh_format() {
    let f = folder();
    let secret = Secret::new("frase");
    let key = f
        .keys
        .generate(&name("nova"), KeyKind::Ed25519, Some(&secret))
        .unwrap();
    assert_eq!((key.kind.as_str(), key.encrypted), ("Ed25519", true));

    let private = f.read(".ssh/nova");
    assert!(private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\n"));
    assert!(matches!(
        unlock(&private, None),
        Err(UnlockError::Passphrase)
    ));
    assert!(matches!(
        unlock(&private, Some(&Secret::new("x"))),
        Err(UnlockError::Passphrase)
    ));
    let opened = unlock(&private, Some(&secret)).ok().unwrap();
    let public = key.public.unwrap();
    assert_eq!(
        opened.public_key().fingerprint(HashAlg::Sha256).to_string(),
        public.fingerprint
    );
    assert_eq!(f.read(".ssh/nova.pub").trim(), public.line);
    assert!(public.line.ends_with(" nova"));
}

#[test]
fn never_overwrites_an_existing_file() {
    let f = folder();
    f.write(".ssh/a.pub", "não apague");
    let refused = f.keys.generate(&name("a"), KeyKind::Ed25519, None);
    assert!(matches!(refused, Err(KeyStoreError::AlreadyExists(_))));
    assert_eq!(f.read(".ssh/a.pub"), "não apague");
    assert!(!f.file(".ssh/a").exists());

    f.keys.generate(&name("b"), KeyKind::Ed25519, None).unwrap();
    let before = f.read(".ssh/b");
    assert!(matches!(
        f.keys.rename(&name("b"), &name("a")),
        Err(KeyStoreError::AlreadyExists(_))
    ));
    assert_eq!(f.read(".ssh/b"), before);
}

#[test]
fn lists_only_keys() {
    let f = folder();
    assert!(f.keys.list().unwrap().is_empty());
    f.keys.generate(&name("a"), KeyKind::Ed25519, None).unwrap();
    f.write(".ssh/config", "Host x");
    f.write(".ssh/known_hosts", "x ssh-ed25519 AAAA");
    f.write(".ssh/solta.pub", "ssh-ed25519 AAAA");
    std::fs::create_dir(f.file(".ssh/pasta")).unwrap();
    std::fs::write(f.file(".ssh/binario"), [0xff, 0xfe, 0]).unwrap();
    let names: Vec<_> = f.keys.list().unwrap().into_iter().map(|k| k.name).collect();
    assert_eq!(names, [name("a")]);
}

#[test]
fn renames_and_deletes_both_files() {
    let f = folder();
    f.keys.generate(&name("a"), KeyKind::Ed25519, None).unwrap();
    f.keys.rename(&name("a"), &name("b")).unwrap();
    assert!(f.file(".ssh/b.pub").exists() && !f.file(".ssh/a").exists());
    f.keys.delete(&name("b")).unwrap();
    assert_eq!(std::fs::read_dir(f.file(".ssh")).unwrap().count(), 0);
    assert!(matches!(
        f.keys.delete(&name("b")),
        Err(KeyStoreError::NotFound(_))
    ));
}

#[test]
fn refuses_to_delete_what_is_not_a_key() {
    let f = folder();
    f.write(".ssh/config", "Host x");
    let refused = f.keys.delete(&KeyName::existing("config").unwrap());
    assert!(matches!(refused, Err(KeyStoreError::NotAKey)));
    assert!(f.file(".ssh/config").exists());
}

#[test]
fn a_mismatched_pub_file_does_not_mislead() {
    let f = folder();
    f.keys.generate(&name("a"), KeyKind::Ed25519, None).unwrap();
    f.keys.generate(&name("b"), KeyKind::Ed25519, None).unwrap();
    let own = f.keys.get(&name("a")).unwrap();
    std::fs::copy(f.file(".ssh/b.pub"), f.file(".ssh/a.pub")).unwrap();
    let info = f.keys.get(&name("a")).unwrap().public.unwrap();
    assert_eq!(info.fingerprint, own.public.unwrap().fingerprint);
}

#[test]
fn imports_openssh_keys_without_opening_them() {
    let f = folder();
    f.keys
        .generate(&name("a"), KeyKind::Ed25519, Some(&Secret::new("frase")))
        .unwrap();
    std::fs::rename(f.file(".ssh/a"), f.file("vinda de fora")).unwrap();
    let key = f
        .keys
        .import(&f.file("vinda de fora"), &name("b"), None)
        .unwrap();
    assert!(key.encrypted);
    assert_eq!(f.read(".ssh/b"), f.read("vinda de fora"));

    f.write("texto", "olá");
    let refused = f.keys.import(&f.file("texto"), &name("c"), None);
    assert!(matches!(refused, Err(KeyStoreError::NotAKey)));
}

#[test]
fn converts_protected_keys_from_other_formats() {
    let f = folder();
    let secret = Secret::new("frase");
    let original = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap();
    let mut pem = Vec::new();
    russh::keys::encode_pkcs8_pem_encrypted(&original, b"frase", 1000, &mut pem).unwrap();
    std::fs::write(f.file("chave.pem"), pem).unwrap();

    let source = f.file("chave.pem");
    for wrong in [None, Some(Secret::new("x"))] {
        let refused = f.keys.import(&source, &name("a"), wrong.as_ref());
        assert!(matches!(refused, Err(KeyStoreError::PassphraseRequired)));
    }
    let key = f.keys.import(&source, &name("a"), Some(&secret)).unwrap();
    assert!(key.encrypted);
    let opened = unlock(&f.read(".ssh/a"), Some(&secret)).ok().unwrap();
    assert_eq!(
        opened.public_key().key_data(),
        original.public_key().key_data()
    );
}

#[test]
fn reads_config_with_includes() {
    let f = folder();
    assert_eq!(f.keys.read().unwrap(), "");
    f.write(".ssh/config", "Include conf.d/*.conf nao-existe\nHost a\n");
    f.write(".ssh/conf.d/2.conf", "Host dois");
    f.write(".ssh/conf.d/1.conf", "Host um\nInclude ~/.ssh/config\n");
    f.write(".ssh/conf.d/fora.txt", "Host fora");
    let text = f.keys.read().unwrap();
    assert!(text.starts_with("Host um\n") && text.ends_with("Host dois\nHost a\n"));
    assert!(!text.contains("fora"));
}

#[test]
fn finds_keys_named_in_the_config() {
    let f = folder();
    f.keys.generate(&name("a"), KeyKind::Ed25519, None).unwrap();
    for path in ["~/.ssh/a", "%d/.ssh/a", f.file(".ssh/a").to_str().unwrap()] {
        assert_eq!(f.keys.find(path), Some(name("a")), "{path}");
    }
    for path in ["~/.ssh/b", "~/a", "a", "~/.ssh/../.ssh/a"] {
        assert_eq!(f.keys.find(path), None, "{path}");
    }
}

#[test]
fn backup_brings_the_same_files_back() {
    let (f, other) = (folder(), folder());
    let phrase = Secret::new("frase");
    for (key, phrase) in [("a", None), ("b", Some(&phrase))] {
        let made = f
            .keys
            .generate(&name(key), KeyKind::Ed25519, phrase)
            .unwrap();
        let text = f.keys.text(&name(key)).unwrap();
        let line = made.public.as_ref().unwrap().line.clone();
        other.keys.restore(&name(key), &text, Some(&line)).unwrap();
        let back = other.keys.get(&name(key)).unwrap();
        assert_eq!((back.public, back.encrypted), (made.public, made.encrypted));
        assert_eq!(other.keys.text(&name(key)).unwrap().expose(), text.expose());
        assert!(matches!(
            other.keys.restore(&name(key), &text, None),
            Err(KeyStoreError::AlreadyExists(_))
        ));
    }
    let text = Secret::new("ssh-ed25519 AAAA alguém");
    assert!(matches!(
        other.keys.restore(&name("c"), &text, None),
        Err(KeyStoreError::NotAKey)
    ));
}

/// Lenta sem otimização; rode com `--release -- --ignored`.
#[test]
#[ignore = "gerar RSA de 4096 bits demora"]
fn generates_rsa() {
    let started = std::time::Instant::now();
    let key = folder()
        .keys
        .generate(&name("antiga"), KeyKind::Rsa, None)
        .unwrap();
    println!("RSA em {:?}", started.elapsed());
    assert_eq!(key.kind, "RSA 4096");
}

#[test]
fn a_key_is_read_whole_and_in_one_place() {
    let f = folder();
    for size in [0, 20, 411, 3000] {
        f.write("chave", &"a".repeat(size));
        let text = read_small(&f.file("chave")).unwrap();
        // Se a reserva não bastasse, o texto teria mudado de lugar e deixado um pedaço para trás.
        assert_eq!((text.len(), text.capacity()), (size, size));
    }
    f.write("grande", &"a".repeat(MAX_KEY_FILE as usize + 1));
    let cut = read_small(&f.file("grande")).unwrap();
    assert_eq!(cut.len() as u64, MAX_KEY_FILE);
    // Aqui o sistema informa o tamanho 0, como alguns discos de rede.
    #[cfg(target_os = "linux")]
    assert!(
        !read_small(Path::new("/proc/self/status"))
            .unwrap()
            .is_empty()
    );
}
