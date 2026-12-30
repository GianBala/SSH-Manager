//! Túnel local: uma porta deste computador que chega a um serviço visto pelo servidor.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

use crate::host::HostId;
use crate::target::{Endpoint, TargetError};

pub type TunnelId = String;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TunnelError {
    #[error("a porta deste computador deve ficar entre 1 e 65535")]
    LocalPort,
    #[error("escreva o destino como endereço:porta, por exemplo localhost:5432")]
    Destination,
    #[error("destino inválido: {0}")]
    Target(#[from] TargetError),
}

/// Serviço no outro lado do túnel, com o endereço como o servidor o vê.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination(Endpoint);

impl Destination {
    pub fn address(&self) -> &str {
        self.0.address()
    }

    pub fn port(&self) -> u16 {
        self.0.port()
    }
}

impl FromStr for Destination {
    type Err = TunnelError;

    fn from_str(text: &str) -> Result<Self, TunnelError> {
        let (address, port) = text
            .trim()
            .rsplit_once(':')
            .ok_or(TunnelError::Destination)?;
        // Um IPv6 precisa de colchetes; sem eles, a última parte dele passaria por porta.
        if address.contains(':') && !(address.starts_with('[') && address.ends_with(']')) {
            return Err(TunnelError::Destination);
        }
        let port = port.parse().map_err(|_| TunnelError::Destination)?;
        Ok(Self(Endpoint::new(address, port)?))
    }
}

impl fmt::Display for Destination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.address().contains(':') {
            write!(f, "[{}]:{}", self.address(), self.port())
        } else {
            write!(f, "{}:{}", self.address(), self.port())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelDraft {
    pub name: String,
    pub local_port: u16,
    pub host: HostId,
    pub destination: Destination,
}

impl TunnelDraft {
    pub fn cleaned(mut self) -> Result<Self, TunnelError> {
        if self.local_port == 0 {
            return Err(TunnelError::LocalPort);
        }
        let name: String = self.name.chars().filter(|c| !c.is_control()).collect();
        self.name = match name.trim() {
            "" => self.destination.to_string(),
            name => name.chars().take(255).collect(),
        };
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    pub id: TunnelId,
    pub details: TunnelDraft,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_destination() {
        for (text, expected) in [
            (" localhost:5432 ", "localhost:5432"),
            ("192.168.0.1:80", "192.168.0.1:80"),
            ("[2001:db8::1]:443", "[2001:db8::1]:443"),
        ] {
            let destination: Destination = text.parse().unwrap();
            assert_eq!(destination.to_string(), expected);
        }
        for bad in [
            "localhost",
            "localhost:",
            "localhost:99999",
            "2001:db8::1:443",
            ":80",
            "a b:80",
            "x:0",
        ] {
            assert!(bad.parse::<Destination>().is_err(), "{bad}");
        }
    }

    #[test]
    fn a_tunnel_without_a_name_uses_the_destination() {
        let draft = TunnelDraft {
            name: " ".into(),
            local_port: 5433,
            host: "h".into(),
            destination: "bd:5432".parse().unwrap(),
        };
        assert_eq!(draft.clone().cleaned().unwrap().name, "bd:5432");
        let no_port = TunnelDraft {
            local_port: 0,
            ..draft
        };
        assert_eq!(no_port.cleaned(), Err(TunnelError::LocalPort));
    }
}
