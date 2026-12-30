//! Implementações concretas das portas da aplicação.

pub mod backup_file;
pub mod database;
pub mod diagnostics;
pub mod files;
pub mod known_hosts;
pub mod local_files;
pub mod local_ports;
pub mod local_shell;
pub mod sealed_box;
mod sftp;
pub mod ssh;
pub mod ssh_directory;
pub mod text_editor;
pub mod transcripts;
pub mod vault;
