//! O sinal que o aplicativo deixa no servidor para dizer que uma conexão é de um túnel.
//!
//! O servidor não conta a ninguém os túneis que abre. O sinal é um programa que só espera, e que
//! Este computador reconhece do outro lado.

use sshm_domain::os::Os;

/// O nome do sinal na linha de comando dele.
pub const NAME: &str = "sshm-tunel";

/// O programa que espera no Windows. Lá, só um administrador vê a linha de comando dos processos do
/// servidor; aos demais, resta o nome, e ninguém deixa este aberto por uma conexão.
pub const WINDOWS_PROGRAM: &str = "findstr";

/// O que o sinal responde quando está de pé.
pub const READY: &str = "sshm-pronto";

pub struct Mark {
    pub command: String,
    windows: bool,
}

/// Como o sinal terminou.
pub enum End {
    Code(u32),
    /// O `USR1` do Linux.
    User1,
}

impl Mark {
    /// Só para o OpenSSH: outros servidores, como os de roteadores, podem fechar a conexão inteira
    /// depois de um comando.
    pub fn of(software: &str) -> Option<Self> {
        if !software.contains("OpenSSH") {
            return None;
        }
        let windows = Os::from_software(software) == Some(Os::Windows);
        let command = if windows {
            // Vale no `cmd` e no PowerShell, conforme o que o servidor abre.
            format!("cmd /c \"echo {READY}& {WINDOWS_PROGRAM} {NAME}\"")
        } else {
            format!("sh -c 'echo {READY}; read x' {NAME}")
        };
        Some(Self { command, windows })
    }

    /// Diz se alguém encerrou o sinal de propósito. Ao desligar, o Linux manda `TERM` e `HUP` a todos
    /// os processos, e o túnel deve voltar depois: por isso, Este computador usa outro aviso.
    pub fn was_dismissed(&self, end: &End) -> bool {
        match end {
            End::User1 => !self.windows,
            // O `taskkill` deixa 1. No Linux, um shell no meio do caminho informa 128 + 10.
            End::Code(code) => *code == if self.windows { 1 } else { 138 },
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LINUX: &str = "SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13";
    const WINDOWS: &str = "SSH-2.0-OpenSSH_for_Windows_9.5";

    #[test]
    fn speaks_the_language_of_each_server() {
        let command = |software| Mark::of(software).map(|m| m.command);
        assert_eq!(
            command(LINUX).unwrap(),
            "sh -c 'echo sshm-pronto; read x' sshm-tunel"
        );
        assert_eq!(
            command(WINDOWS).unwrap(),
            "cmd /c \"echo sshm-pronto& findstr sshm-tunel\""
        );
        for other in ["SSH-2.0-dropbear_2024.86", "SSH-2.0-ROSSSH", ""] {
            assert!(command(other).is_none(), "{other}");
        }
    }

    #[test]
    fn only_a_dismissal_is_a_dismissal() {
        let (linux, windows) = (Mark::of(LINUX).unwrap(), Mark::of(WINDOWS).unwrap());
        assert!(linux.was_dismissed(&End::User1));
        assert!(linux.was_dismissed(&End::Code(138)));
        assert!(windows.was_dismissed(&End::Code(1)));
        for code in [0, 1, 129, 143] {
            assert!(!linux.was_dismissed(&End::Code(code)), "{code}");
        }
        // Como o Windows encerra os programas ao desligar.
        assert!(!windows.was_dismissed(&End::Code(0x3A)));
        assert!(!windows.was_dismissed(&End::Code(0)));
    }
}
