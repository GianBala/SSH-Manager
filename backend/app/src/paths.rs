//! Onde ficam os arquivos. As variáveis de ambiente apontam para outras pastas, para os testes
//! não tocarem nos dados reais.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

pub struct Paths {
    pub home: PathBuf,
    /// Chaves e `known_hosts`, a mesma pasta do comando `ssh`.
    pub ssh: PathBuf,
    /// Hosts e, sem um cofre do sistema, o cofre cifrado.
    pub data: PathBuf,
    /// Saídas de terminal guardadas a pedido do usuário.
    pub transcripts: PathBuf,
    /// Cópias dos arquivos remotos abertos no editor.
    pub edits: PathBuf,
    /// Nome do aplicativo no cofre do sistema.
    pub vault_service: String,
}

fn from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

impl Paths {
    pub fn resolve(app: &AppHandle) -> tauri::Result<Self> {
        let home = app.path().home_dir()?;
        let ssh = from_env("SSH_MANAGER_SSH_DIR").unwrap_or_else(|| home.join(".ssh"));
        let (data, documents, vault_service) = match from_env("SSH_MANAGER_DATA_DIR") {
            // Dados separados também precisam de entradas separadas no cofre.
            Some(dir) => {
                let service = format!("SSH Manager ({})", dir.display());
                (dir.clone(), dir.join("documentos"), service)
            }
            None => (
                app.path().app_data_dir()?,
                // Nem todo Linux tem uma pasta de documentos definida.
                app.path().document_dir().unwrap_or_else(|_| home.clone()),
                "SSH Manager".to_owned(),
            ),
        };
        Ok(Self {
            home,
            ssh,
            edits: data.join("edicoes"),
            transcripts: documents.join("ssh-logs"),
            vault_service,
            data,
        })
    }
}
