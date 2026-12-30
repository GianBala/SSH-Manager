//! Impede que uma camada passe a depender de outra na direção errada.
//! Uma dependência nova nas camadas internas exige mudar esta lista de propósito.

#![allow(clippy::unwrap_used)]

use std::path::Path;

fn dependencies(manifest: &str) -> Vec<String> {
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(manifest),
    )
    .unwrap();
    let mut section = "";
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']);
            // Forma `[dependencies.nome]`, inclusive dentro de `target.*`.
            if let Some((_, name)) = section.rsplit_once("dependencies.") {
                found.push(name.to_owned());
            }
        } else if section.ends_with("dependencies")
            && !section.ends_with("dev-dependencies")
            && !line.starts_with('#')
            && let Some((name, _)) = line.split_once('=')
        {
            found.push(name.split('.').next().unwrap().trim().to_owned());
        }
    }
    found
}

fn assert_only(manifest: &str, allowed: &[&str]) {
    let found = dependencies(manifest);
    assert!(!found.is_empty(), "nenhuma dependência lida de {manifest}");
    for name in found {
        assert!(
            allowed.contains(&name.as_str()),
            "{manifest} não pode depender de {name}"
        );
    }
}

#[test]
fn domain_depends_on_no_other_layer() {
    assert_only("crates/domain/Cargo.toml", &["thiserror", "zeroize"]);
}

#[test]
fn application_depends_only_on_the_domain() {
    assert_only(
        "crates/application/Cargo.toml",
        &["sshm-domain", "async-trait", "log", "thiserror", "tokio"],
    );
}

#[test]
fn infrastructure_does_not_know_the_app() {
    for name in dependencies("crates/infrastructure/Cargo.toml") {
        assert!(
            !name.starts_with("tauri") && name != "ssh-manager",
            "{name}"
        );
    }
}

#[test]
fn app_reaches_ssh_and_database_only_through_infrastructure() {
    for name in dependencies("app/Cargo.toml") {
        assert!(
            !["russh", "russh-sftp", "rusqlite", "keyring", "portable-pty"]
                .contains(&name.as_str()),
            "{name}"
        );
    }
}
