use crate::key::KeyName;
use crate::os::Os;
use crate::snippet::SnippetId;
use crate::target::{Target, TargetError};

pub type HostId = String;

/// Como o usuário entra no servidor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostAuth {
    /// Senha guardada no cofre ou pedida na hora.
    Password,
    /// Chave de `~/.ssh`.
    Key(KeyName),
}

/// Campos que o usuário edita. O salvamento é automático, então podem estar incompletos;
/// a validação para conectar acontece em [`Host::target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDraft {
    pub name: String,
    pub group: String,
    pub address: String,
    pub port: u16,
    pub user: String,
    pub auth: HostAuth,
    /// Executado assim que a sessão abre.
    pub snippet: Option<SnippetId>,
}

impl HostDraft {
    const MAX_TEXT: usize = 255;

    /// Com quem e onde se entra. Uma senha guardada só vale para o destino em que foi informada.
    pub fn login(&self) -> String {
        format!(
            "{}@{}:{}",
            self.user,
            self.address.to_lowercase(),
            self.port
        )
    }

    /// Remove espaços das pontas e caracteres de controle, e limita o tamanho dos textos.
    pub fn cleaned(mut self) -> Self {
        for text in [
            &mut self.name,
            &mut self.group,
            &mut self.address,
            &mut self.user,
        ] {
            *text = text
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(Self::MAX_TEXT)
                .collect();
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub id: HostId,
    pub details: HostDraft,
    /// `None` enquanto a identificação não foi tentada.
    pub os: Option<Os>,
    /// Última conexão, em segundos desde 1970.
    pub last_connected: Option<i64>,
}

impl Host {
    pub fn target(&self) -> Result<Target, TargetError> {
        let d = &self.details;
        Target::new(&d.address, d.port, &d.user)
    }

    /// Nome para mostrar, mesmo se o usuário não deu um.
    pub fn label(&self) -> &str {
        if self.details.name.is_empty() {
            &self.details.address
        } else {
            &self.details.name
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_texts() {
        let draft = HostDraft {
            name: "  Web\n produção ".into(),
            group: "g".repeat(400),
            address: " a ".into(),
            port: 22,
            user: "u\0".into(),
            auth: HostAuth::Password,
            snippet: None,
        }
        .cleaned();
        assert_eq!(draft.name, "Web produção");
        assert_eq!(draft.group.len(), 255);
        assert_eq!((draft.address.as_str(), draft.user.as_str()), ("a", "u"));
    }
}
