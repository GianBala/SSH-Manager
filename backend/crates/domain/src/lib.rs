//! Regras e conceitos do SSH Manager, sem rede, banco ou tela.

pub mod authorized_keys;
pub mod external;
pub mod file_group;
pub mod files;
pub mod host;
pub mod key;
pub mod key_limits;
pub mod name_query;
pub mod os;
pub mod pattern;
pub mod reconnection;
pub mod secret;
pub mod server_config;
pub mod server_identity;
pub mod snippet;
pub mod ssh_config;
pub mod target;
pub mod terminal;
pub mod text;
pub mod this_computer;
pub mod tunnel;
