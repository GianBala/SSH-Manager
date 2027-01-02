//! Cifra dados com uma senha: Argon2id deriva a chave e XChaCha20-Poly1305 cifra e autentica.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::Serialize;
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

/// Só conta o que receberia.
struct Counter(usize);

impl std::io::Write for Counter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0 += data.len();
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Escreve em JSON um conteúdo com segredos.
///
/// O espaço é reservado de uma vez. Se ele crescesse aos poucos, cada mudança de lugar deixaria para
/// trás, na memória, um pedaço que ninguém apaga.
pub fn to_json(content: &impl Serialize) -> serde_json::Result<Zeroizing<Vec<u8>>> {
    let mut size = Counter(0);
    serde_json::to_writer(&mut size, content)?;
    let mut json = Zeroizing::new(Vec::with_capacity(size.0));
    serde_json::to_writer(&mut *json, content)?;
    Ok(json)
}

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
        let sealed = XChaCha20Poly1305::new((&*self.key).into())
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
        let key = Self::derive(password, *split(label, file)?.0)?;
        Ok(key.reopen(label, file)?.map(|content| (key, content)))
    }

    /// Abre de novo sem a senha. `None` se o arquivo não foi gravado com esta chave.
    pub fn reopen(&self, label: &[u8], file: &[u8]) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let (_, nonce, sealed) = split(label, file)?;
        let opened = XChaCha20Poly1305::new((&*self.key).into()).decrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: sealed,
                aad: label,
            },
        );
        Ok(opened.ok().map(Zeroizing::new))
    }
}

/// O sal, o nonce e o conteúdo cifrado de um arquivo.
type Parts<'a> = (&'a [u8; SALT], &'a [u8; NONCE], &'a [u8]);

fn split<'a>(label: &[u8], file: &'a [u8]) -> Result<Parts<'a>, String> {
    file.strip_prefix(label)
        .and_then(|rest| rest.split_first_chunk())
        .and_then(|(salt, rest)| {
            let (nonce, sealed) = rest.split_first_chunk()?;
            Some((salt, nonce, sealed))
        })
        .ok_or_else(|| "arquivo em formato desconhecido".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_written_without_changing_place() {
        let content = vec!["aspas \" e ação"; 500];
        let json = to_json(&content).unwrap();
        assert_eq!(*json, serde_json::to_vec(&content).unwrap());
        assert_eq!(json.capacity(), json.len());
    }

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
