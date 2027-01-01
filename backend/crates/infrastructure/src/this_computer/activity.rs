//! O que cada pessoa conectada abriu, pelos processos abaixo do que a atende.

use sshm_application::ports::Activity;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use super::incoming::may_be_child;

/// O que um processo diz da conexão que o abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Do próprio servidor, que usa mais de um por conexão.
    Server,
    /// Está em um terminal.
    Terminal,
    Files,
    /// O sinal que o aplicativo deixa em um túnel.
    Tunnel,
    Other,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Seen {
    pub pid: u32,
    pub parent: u32,
    /// 0 se o sistema não informar.
    pub started: u64,
    pub kind: Kind,
}

/// Só os números, os nomes e os pais de todos os processos.
pub(super) fn all_processes() -> System {
    let mut system = System::new();
    let details = ProcessRefreshKind::nothing().without_tasks();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, details);
    system
}

/// Programas que só existem para levar arquivos.
pub(super) fn moves_files(name: &str) -> bool {
    ["sftp-server", "scp", "rsync"].contains(&name)
}

fn children(seen: &[Seen], pid: u32, started: u64) -> impl Iterator<Item = &Seen> {
    seen.iter()
        .filter(move |s| s.parent == pid && may_be_child(started, s.started))
}

/// O que foi aberto pela conexão que este processo do servidor atende.
pub(super) fn activity(seen: &[Seen], pid: u32, started: u64) -> Activity {
    let mut found = Activity::default();
    for child in children(seen, pid, started) {
        match child.kind {
            Kind::Server => {
                let inner = activity(seen, child.pid, child.started);
                found.terminal |= inner.terminal;
                found.command |= inner.command;
                found.files |= inner.files;
                found.tunnel |= inner.tunnel;
            }
            Kind::Terminal => found.terminal = true,
            _ if reaches(seen, child, Kind::Tunnel) => found.tunnel = true,
            _ if reaches(seen, child, Kind::Files) => found.files = true,
            _ => found.command = true,
        }
    }
    found
}

/// Um shell pode ficar no meio do caminho. Mais do que isso já é obra do próprio programa.
const SHELLS: u32 = 2;

fn reaches(seen: &[Seen], from: &Seen, kind: Kind) -> bool {
    let mut level = vec![from];
    for _ in 0..=SHELLS {
        if level.iter().any(|s| s.kind == kind) {
            return true;
        }
        let next = level
            .iter()
            .flat_map(|s| children(seen, s.pid, s.started))
            .collect();
        level = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(list: &[(u32, u32, Kind)]) -> Vec<Seen> {
        let one = |&(pid, parent, kind)| Seen {
            pid,
            parent,
            started: 100,
            kind,
        };
        list.iter().map(one).collect()
    }

    fn opened(list: &[(u32, u32, Kind)]) -> Vec<&'static str> {
        let Activity {
            terminal,
            command,
            files,
            tunnel,
        } = activity(&seen(list), 1, 100);
        [
            (terminal, "terminal"),
            (command, "comando"),
            (files, "arquivos"),
            (tunnel, "túnel"),
        ]
        .into_iter()
        .filter_map(|(is, name)| is.then_some(name))
        .collect()
    }

    #[test]
    fn tells_what_a_connection_opened() {
        use Kind::*;
        let none: [&str; 0] = [];
        assert_eq!(opened(&[(2, 1, Server)]), none);
        assert_eq!(opened(&[(2, 1, Server), (3, 2, Terminal)]), ["terminal"]);
        // Quem entra como root é atendido direto pelo primeiro processo.
        assert_eq!(opened(&[(3, 1, Other)]), ["comando"]);
        assert_eq!(opened(&[(2, 1, Server), (3, 2, Files)]), ["arquivos"]);
        assert_eq!(opened(&[(2, 1, Server), (3, 2, Tunnel)]), ["túnel"]);
        // O terminal e os arquivos do aplicativo usam a mesma conexão.
        let both = [(2, 1, Server), (3, 2, Terminal), (4, 2, Files)];
        assert_eq!(opened(&both), ["terminal", "arquivos"]);
    }

    #[test]
    fn a_shell_in_between_does_not_hide_the_program() {
        use Kind::*;
        // No Windows, o `cmd` abre o programa, e um `conhost` que não é um terminal da pessoa.
        let windows = [(3, 1, Other), (4, 3, Terminal), (5, 3, Files)];
        assert_eq!(opened(&windows), ["arquivos"]);
        let command = [(3, 1, Other), (4, 3, Terminal), (5, 3, Other)];
        assert_eq!(opened(&command), ["comando"]);
        let mark = [
            (3, 1, Other),
            (4, 3, Terminal),
            (5, 3, Other),
            (6, 5, Tunnel),
        ];
        assert_eq!(opened(&mark), ["túnel"]);
        // Um script que copia arquivos continua sendo um comando.
        let script = [(3, 1, Other), (4, 3, Other), (5, 4, Other), (6, 5, Files)];
        assert_eq!(opened(&script), ["comando"]);
        // O que a pessoa faz dentro do terminal não muda o que ela abriu.
        assert_eq!(opened(&[(3, 1, Terminal), (4, 3, Files)]), ["terminal"]);
    }

    #[test]
    fn a_reused_number_says_nothing_of_the_connection() {
        let mut list = seen(&[(3, 1, Kind::Terminal)]);
        for started in [0, 99] {
            list[0].started = started;
            assert_eq!(activity(&list, 1, 100), Activity::default());
        }
    }
}
