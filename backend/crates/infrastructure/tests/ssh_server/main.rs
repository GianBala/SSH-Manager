//! Testes contra um servidor OpenSSH real e descartável.
//!
//! docker build -t sshm-sshd-teste crates/infrastructure/tests/sshd
//! docker run -d --rm -p 127.0.0.1:2222:22 -p 127.0.0.1:2201-2205:2201-2205 sshm-sshd-teste
//! cargo test -p sshm-infrastructure --test ssh_server -- --ignored

#![allow(clippy::unwrap_used)]

mod app;
mod files;
mod terminal;
mod tunnels;
