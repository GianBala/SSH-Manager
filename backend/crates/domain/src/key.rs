use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum KeyNameError {
    #[error("dê um nome à chave")]
    Empty,
    #[error("o nome da chave aceita letras sem acento, números, ponto, hífen e sublinhado")]
    InvalidCharacter,
    #[error("este nome é reservado, escolha outro")]
    Reserved,
}

/// Nome do arquivo da chave dentro de `~/.ssh`. Nunca contém um caminho.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyName(String);

impl KeyName {
    /// Arquivos que o OpenSSH usa para outros fins.
    const RESERVED: [&str; 7] = [
        "config",
        "known_hosts",
        "known_hosts.old",
        "authorized_keys",
        "authorized_keys2",
        "environment",
        "rc",
    ];
    /// Nomes de dispositivos, que o Windows não aceita como arquivo.
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

    pub fn new(name: &str) -> Result<Self, KeyNameError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(KeyNameError::Empty);
        }
        let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@');
        if name.len() > 100
            || name.starts_with(['.', '-'])
            || name.ends_with('.')
            || !name.chars().all(valid)
        {
            return Err(KeyNameError::InvalidCharacter);
        }
        let lower = name.to_lowercase();
        let stem = lower.split('.').next().unwrap_or_default();
        let numbered_device = stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.ends_with(|c: char| c.is_ascii_digit());
        if lower.ends_with(".pub")
            || Self::RESERVED.contains(&lower.as_str())
            || Self::DEVICES.contains(&stem)
            || numbered_device
        {
            return Err(KeyNameError::Reserved);
        }
        Ok(Self(name.to_owned()))
    }

    /// Aceita o nome de um arquivo que já existe, mesmo fora das regras para nomes novos,
    /// desde que não aponte para outra pasta.
    pub fn existing(name: &str) -> Option<Self> {
        let inside = !name.contains(['/', '\\', ':']) && !name.chars().any(char::is_control);
        (inside && !matches!(name, "" | "." | "..")).then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Ed25519,
    /// RSA de 4096 bits, para servidores antigos.
    Rsa,
}

/// O que se pode mostrar sobre uma chave, sem nada da parte privada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    pub name: KeyName,
    /// Descrição do tipo, como `Ed25519` ou `RSA 4096`.
    pub kind: String,
    pub encrypted: bool,
    /// Ausentes quando a chave é protegida, está em formato antigo e não tem o `.pub`.
    pub public: Option<PublicKeyInfo>,
    /// Data do arquivo, em segundos desde 1970.
    pub created: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKeyInfo {
    pub fingerprint: String,
    /// Uma linha no formato `authorized_keys`.
    pub line: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_usual_names() {
        for name in ["id_ed25519", "trabalho", "eu@casa", "chave.antiga-2"] {
            assert_eq!(KeyName::new(name).unwrap().as_str(), name);
        }
    }

    #[test]
    fn rejects_paths_and_reserved_names() {
        for name in [
            "../x", "a/b", "a\\b", "C:x", ".oculta", "-rf", "a b", "chavé", "x.",
        ] {
            assert_eq!(
                KeyName::new(name),
                Err(KeyNameError::InvalidCharacter),
                "{name}"
            );
        }
        for name in [
            "config",
            "Known_Hosts",
            "id.pub",
            "nul",
            "CON.txt",
            "com1",
            "authorized_keys",
        ] {
            assert_eq!(KeyName::new(name), Err(KeyNameError::Reserved), "{name}");
        }
        assert_eq!(KeyName::new("  "), Err(KeyNameError::Empty));
        assert!(KeyName::existing("chave velha").is_some());
        for name in ["", "..", "../x", "a\\b", "C:x"] {
            assert_eq!(KeyName::existing(name), None, "{name}");
        }
    }
}
