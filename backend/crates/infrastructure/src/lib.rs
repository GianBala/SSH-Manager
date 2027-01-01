//! Implementações concretas das portas da aplicação.

pub mod backup_file;
pub mod database;
pub mod diagnostics;
pub mod external_connections;
pub mod files;
pub mod known_hosts;
pub mod local_files;
pub mod local_ports;
pub mod local_shell;
pub mod programs;
pub mod sealed_box;
mod sftp;
pub mod ssh;
pub mod ssh_directory;
pub mod this_computer;
pub mod transcripts;
mod tunnel_mark;
pub mod vault;
