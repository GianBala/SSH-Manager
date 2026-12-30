//! Cifra dados com uma senha: Argon2id deriva a chave e XChaCha20-Poly1305 cifra e autentica.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sshm_domain::secret::Secret;
use zeroize::Zeroizing;

const SALT: usize = 16;
const NONCE: usize = 24;
/// 64 MiB e 3 passagens: cerca de um décimo de segundo aqui, caro para quem tenta adivinhar.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;

/// Chave derivada de uma senha e do sal com que ela foi derivada.
#[derive(Clone)]
pub struct BoxKey {
    salt: [u8; SALT],
    key: Zeroizing<[u8; 32]>,
}

/// Conteúdo aberto e a chave dele, para gravar de novo sem pedir a senha.
pub type Opened = (BoxKey, Zeroizing<Vec<u8>>);

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

impl BoxKey {
    pub fn create(password: &Secret) -> Result<Self, String> {
        Self::derive(password, random()?)
    }

    fn derive(password: &Secret, salt: [u8; SALT]) -> Result<Self, String> {
        let params = Params::new(MEMORY_KIB, PASSES, 1, Some(32)).map_err(|e| e.to_string())?;
        let mut key = Zeroizing::new([0; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.expose().as_bytes(), &salt, key.as_mut())
            .map_err(|e| e.to_string())?;
        Ok(Self { salt, key })
    }

    /// `label` identifica o tipo e a versão do arquivo, e também é autenticado.
    pub fn seal(&self, label: &[u8], content: &[u8]) -> Result<Vec<u8>, String> {
        // Um nonce novo por gravação; com 24 bytes aleatórios a repetição é desprezível.
        let nonce: [u8; NONCE] = random()?;
        let sealed = XChaCha20Poly1305::new(&(*self.key).into())
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: content,
                    aad: label,
                },
            )
            .map_err(|_| "falha ao cifrar".to_owned())?;
        Ok([label, &self.salt, &nonce, &sealed].concat())
    }

    /// Abre um conteúdo cifrado. `None` se a senha estiver errada ou o arquivo, alterado.
    pub fn open(password: &Secret, label: &[u8], file: &[u8]) -> Result<Option<Opened>, String> {
        let parts = file
            .strip_prefix(label)
            .and_then(|rest| rest.split_first_chunk::<SALT>())
            .and_then(|(salt, rest)| Some((salt, rest.split_first_chunk::<NONCE>()?)));
        let Some((salt, (nonce, sealed))) = parts else {
            return Err("arquivo em formato desconhecido".into());
        };
        let key = Self::derive(password, *salt)?;
        let opened = XChaCha20Poly1305::new(&(*key.key).into()).decrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: sealed,
                aad: label,
            },
        );
        Ok(opened.ok().map(|content| (key, Zeroizing::new(content))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_with_the_right_password_and_untouched() {
        let password = Secret::new("senha mestra");
        let mut file = BoxKey::create(&password)
            .unwrap()
            .seal(b"T1", b"segredo")
            .unwrap();
        assert!(!file.windows(7).any(|w| w == b"segredo"));
        let (_, content) = BoxKey::open(&password, b"T1", &file).unwrap().unwrap();
        assert_eq!(*content, b"segredo");
        assert!(
            BoxKey::open(&Secret::new("outra"), b"T1", &file)
                .unwrap()
                .is_none()
        );
        assert!(BoxKey::open(&password, b"T2", &file).is_err());
        *file.last_mut().unwrap() ^= 1;
        assert!(BoxKey::open(&password, b"T1", &file).unwrap().is_none());
        assert!(BoxKey::open(&password, b"T1", b"T1curto").is_err());
    }

    #[test]
    fn each_save_uses_a_new_nonce() {
        let key = BoxKey::create(&Secret::new("x")).unwrap();
        assert_ne!(
            key.seal(b"T1", b"a").unwrap(),
            key.seal(b"T1", b"a").unwrap()
        );
    }
}
