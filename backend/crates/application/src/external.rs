//! Conexões SSH abertas neste computador por outros programas.

use std::sync::Arc;

use sshm_domain::external::is_at;
use sshm_domain::host::Host;

use crate::ports::{
    ExternalConnections, ExternalError, ExternalProcess, HostRepository, ProcessId,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalConnection {
    pub process: ExternalProcess,
    /// Nome do host cadastrado que tem este destino.
    pub host: Option<String>,
}

pub struct External {
    connections: Arc<dyn ExternalConnections>,
    hosts: Arc<dyn HostRepository>,
}

impl External {
    pub fn new(connections: Arc<dyn ExternalConnections>, hosts: Arc<dyn HostRepository>) -> Self {
        Self { connections, hosts }
    }

    /// Das mais antigas às mais novas. É demorado para a thread das sessões.
    pub fn list(&self) -> Result<Vec<ExternalConnection>, ExternalError> {
        let mut processes = self.connections.list()?;
        if processes.is_empty() {
            return Ok(Vec::new());
        }
        processes.sort_by_key(|p| (p.id.started, p.id.pid));
        // Sem os hosts, ainda dá para mostrar os destinos.
        let hosts = self.hosts.list().unwrap_or_default();
        let connections = processes.into_iter().map(|process| ExternalConnection {
            host: host_of(&process, &hosts).map(|h| h.label().to_owned()),
            process,
        });
        Ok(connections.collect())
    }

    pub fn end(&self, id: ProcessId) -> Result<(), ExternalError> {
        let ended = self.connections.end(id);
        match &ended {
            Ok(()) => log::info!("conexão de fora do app: encerrada pelo usuário"),
            Err(error) => log::warn!("conexão de fora do app: {error}"),
        }
        ended
    }
}

fn host_of<'a>(process: &ExternalProcess, hosts: &'a [Host]) -> Option<&'a Host> {
    let asked = process.destination.as_ref();
    let by_name = hosts.iter().find(|h| asked.is_some_and(|d| d.is(h)));
    by_name.or_else(|| {
        // O usuário informado vale mais que o endereço: pode haver um host para cada um.
        let user = asked.and_then(|d| d.user.as_deref());
        hosts.iter().find(|h| {
            let known = &h.details.user;
            user.is_none_or(|u| known.is_empty() || u == known)
                && process.remotes.iter().any(|r| is_at(h, r.ip(), r.port()))
        })
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use sshm_domain::external::SshDestination;
    use sshm_domain::host::{HostAuth, HostDraft};

    use super::*;
    use crate::fakes::MemoryHosts;
    use crate::ports::OpenedBy;

    struct Fixed(Vec<ExternalProcess>);

    impl ExternalConnections for Fixed {
        fn list(&self) -> Result<Vec<ExternalProcess>, ExternalError> {
            Ok(self.0.clone())
        }
        fn end(&self, _: ProcessId) -> Result<(), ExternalError> {
            Err(ExternalError::Gone)
        }
    }

    fn process(started: u64, asked: Option<(&str, &str)>, remote: &str) -> ExternalProcess {
        ExternalProcess {
            id: ProcessId { pid: 1, started },
            program: "ssh".into(),
            windowed: false,
            opened_by: OpenedBy::User,
            destination: asked.map(|(user, address)| SshDestination {
                user: Some(user.into()),
                address: address.into(),
                port: None,
            }),
            remotes: vec![remote.parse().unwrap()],
            mine: true,
        }
    }

    #[test]
    fn names_the_registered_host() {
        let hosts = Arc::new(MemoryHosts::default());
        for (name, user) in [("site", "ana"), ("banco", "bia")] {
            let details = HostDraft {
                name: name.into(),
                group: String::new(),
                address: "10.0.0.5".into(),
                port: 22,
                user: user.into(),
                auth: HostAuth::Password,
                snippet: None,
                folder: String::new(),
            };
            hosts.insert(&details).unwrap();
        }
        let processes = vec![
            process(4, Some(("eva", "10.0.0.5")), "10.0.0.5:22"),
            process(3, None, "10.0.0.9:22"),
            // Um apelido do arquivo de configuração, reconhecido pelo endereço de rede.
            process(2, Some(("bia", "apelido")), "10.0.0.5:22"),
            process(1, None, "10.0.0.5:22"),
        ];
        let external = External::new(Arc::new(Fixed(processes)), hosts);
        let found = external.list().unwrap();
        let names: Vec<_> = found.iter().map(|c| c.host.as_deref()).collect();
        assert_eq!(names, [Some("site"), Some("banco"), None, None]);
    }
}
