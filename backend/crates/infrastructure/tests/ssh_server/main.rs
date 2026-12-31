//! Testes contra um servidor OpenSSH real e descartável.
//!
//! docker build -t sshm-sshd-teste crates/infrastructure/tests/sshd
//! docker run -d --rm --sysctl net.ipv4.ip_unprivileged_port_start=1024 -p 127.0.0.1:2222:22 -p 127.0.0.1:2201-2209:2201-2209 sshm-sshd-teste
//! cargo test -p sshm-infrastructure --test ssh_server -- --ignored

#![allow(clippy::unwrap_used)]

mod app;
mod files;
mod terminal;
mod tunnels;
