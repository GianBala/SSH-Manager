use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TargetError {
    #[error("informe o endereço do servidor")]
    EmptyAddress,
    #[error("o endereço contém caracteres inválidos")]
    InvalidAddress,
    #[error("a porta deve ficar entre 1 e 65535")]
    InvalidPort,
    #[error("informe o usuário")]
    EmptyUser,
    #[error("o usuário contém caracteres inválidos")]
    InvalidUser,
}

/// Servidor e porta. É por eles que a identidade do servidor é lembrada.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Endpoint {
    address: String,
    port: u16,
}

impl Endpoint {
    pub fn new(address: &str, port: u16) -> Result<Self, TargetError> {
        // Endereços IPv6 podem vir entre colchetes; o DNS não diferencia maiúsculas.
        let address = address.trim();
        let address = address
            .strip_prefix('[')
            .and_then(|a| a.strip_suffix(']'))
            .unwrap_or(address)
            .to_lowercase();
        if address.is_empty() {
            return Err(TargetError::EmptyAddress);
        }
        // Vírgula, "*", "#" e afins têm significado próprio no arquivo known_hosts.
        let allowed = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%');
        if address.starts_with('-') || !address.chars().all(allowed) {
            return Err(TargetError::InvalidAddress);
        }
        if port == 0 {
            return Err(TargetError::InvalidPort);
        }
        Ok(Self { address, port })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

/// Para onde conectar e com qual usuário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    endpoint: Endpoint,
    user: String,
}

impl Target {
    pub fn new(address: &str, port: u16, user: &str) -> Result<Self, TargetError> {
        let user = user.trim();
        if user.is_empty() {
            return Err(TargetError::EmptyUser);
        }
        if user.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(TargetError::InvalidUser);
        }
        Ok(Self {
            endpoint: Endpoint::new(address, port)?,
            user: user.to_owned(),
        })
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub fn user(&self) -> &str {
        &self.user
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_the_address() {
        let e = Endpoint::new("  Servidor.Exemplo.COM ", 22).unwrap();
        assert_eq!(e.address(), "servidor.exemplo.com");
        assert_eq!(
            Endpoint::new("[2001:DB8::1]", 22).unwrap().address(),
            "2001:db8::1"
        );
    }

    #[test]
    fn rejects_addresses_that_would_corrupt_known_hosts() {
        for bad in [
            "a b",
            "a,b",
            "*.exemplo.com",
            "#x",
            "a\nb",
            "|1|x",
            "-oProxy",
        ] {
            assert_eq!(
                Endpoint::new(bad, 22),
                Err(TargetError::InvalidAddress),
                "{bad:?}"
            );
        }
        assert_eq!(Endpoint::new("  ", 22), Err(TargetError::EmptyAddress));
        assert_eq!(Endpoint::new("ok", 0), Err(TargetError::InvalidPort));
    }

    #[test]
    fn requires_a_valid_user() {
        assert_eq!(Target::new("a", 22, " "), Err(TargetError::EmptyUser));
        assert_eq!(Target::new("a", 22, "x y"), Err(TargetError::InvalidUser));
        assert_eq!(Target::new("a", 22, " deploy ").unwrap().user(), "deploy");
    }
}
