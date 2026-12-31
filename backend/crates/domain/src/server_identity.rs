/// Chave com que um servidor prova quem é.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerKey {
    /// Tipo da chave, como `ssh-ed25519`.
    pub algorithm: String,
    /// Impressão digital no formato `SHA256:...`.
    pub fingerprint: String,
    /// Chave pública em uma linha, no formato OpenSSH.
    pub encoded: String,
}

impl ServerKey {
    /// Se é uma destas, escritas como no OpenSSH: tipo e chave.
    pub fn is_one_of(&self, keys: &[String]) -> bool {
        let material = |text: &str| {
            let mut fields = text.split_whitespace();
            Some((fields.next()?.to_owned(), fields.next()?.to_owned()))
        };
        let own = material(&self.encoded);
        own.is_some() && keys.iter().any(|k| material(k) == own)
    }

    fn same_as(&self, other: &ServerKey) -> bool {
        self.algorithm == other.algorithm && self.fingerprint == other.fingerprint
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityVerdict {
    Trusted,
    /// Primeira conexão: nada registrado para este servidor.
    Unknown,
    /// Há registro para o servidor e a chave recebida não está nele.
    Changed,
    /// O usuário marcou esta chave como `@revoked`: ela vazou ou não vale mais.
    Revoked,
}

/// Compara a chave recebida com as registradas.
///
/// Uma chave de *outro tipo* também conta como mudança. Tratá-la como primeira
/// conexão permitiria a um intermediário escapar do alerta apenas trocando o tipo.
pub fn judge(presented: &ServerKey, recorded: &[ServerKey]) -> IdentityVerdict {
    if recorded.is_empty() {
        IdentityVerdict::Unknown
    } else if recorded.iter().any(|k| k.same_as(presented)) {
        IdentityVerdict::Trusted
    } else {
        IdentityVerdict::Changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(algorithm: &str, fingerprint: &str) -> ServerKey {
        ServerKey {
            algorithm: algorithm.into(),
            fingerprint: fingerprint.into(),
            encoded: String::new(),
        }
    }

    #[test]
    fn first_connection_is_unknown() {
        assert_eq!(
            judge(&key("ssh-ed25519", "A"), &[]),
            IdentityVerdict::Unknown
        );
    }

    #[test]
    fn any_recorded_key_is_trusted() {
        let recorded = [key("ssh-rsa", "R"), key("ssh-ed25519", "A")];
        assert_eq!(
            judge(&key("ssh-ed25519", "A"), &recorded),
            IdentityVerdict::Trusted
        );
    }

    #[test]
    fn different_key_is_a_change() {
        let recorded = [key("ssh-ed25519", "A")];
        assert_eq!(
            judge(&key("ssh-ed25519", "B"), &recorded),
            IdentityVerdict::Changed
        );
    }

    #[test]
    fn different_algorithm_is_a_change_not_a_first_connection() {
        let recorded = [key("ssh-ed25519", "A")];
        assert_eq!(
            judge(&key("ssh-rsa", "R"), &recorded),
            IdentityVerdict::Changed
        );
    }
}
