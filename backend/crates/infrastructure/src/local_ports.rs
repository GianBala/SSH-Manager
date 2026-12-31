//! Portas deste computador, para os túneis.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use async_trait::async_trait;
use sshm_application::ports::{LocalPortError, LocalPorts, PortListener, Stream};
use tokio::net::{TcpListener, TcpStream};

/// Só aceita ligações deste computador: a rede não pode alcançar os túneis.
pub struct LoopbackPorts;

#[async_trait]
impl LocalPorts for LoopbackPorts {
    async fn listen(&self, port: u16) -> Result<Box<dyn PortListener>, LocalPortError> {
        let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|e| match e.kind() {
                io::ErrorKind::AddrInUse => LocalPortError::InUse(port),
                io::ErrorKind::PermissionDenied => LocalPortError::Reserved(port),
                _ => LocalPortError::Other(e.to_string()),
            })?;
        // `localhost` costuma tentar o IPv6 antes. Atender nele evita a espera, mas nem todo
        // computador o tem.
        let v6 = TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await.ok();
        Ok(Box::new(Loopback { v4, v6 }))
    }
}

struct Loopback {
    v4: TcpListener,
    v6: Option<TcpListener>,
}

impl Loopback {
    async fn next(&self) -> io::Result<TcpStream> {
        let (stream, _) = match &self.v6 {
            Some(v6) => tokio::select! {
                accepted = self.v4.accept() => accepted?,
                accepted = v6.accept() => accepted?,
            },
            None => self.v4.accept().await?,
        };
        // Sem isto, respostas pequenas esperam para serem agrupadas.
        stream.set_nodelay(true)?;
        Ok(stream)
    }
}

#[async_trait]
impl PortListener for Loopback {
    async fn accept(&mut self) -> Box<dyn Stream> {
        loop {
            match self.next().await {
                Ok(stream) => return Box::new(stream),
                // Falhas aqui são da ligação que chegava, ou passageiras.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// Uma porta que acabou de ser liberada. Outro teste pode ocupá-la antes, então vale insistir.
    async fn listen_on_a_released_port() -> (u16, Box<dyn PortListener>) {
        for _ in 0..20 {
            let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = taken.local_addr().unwrap().port();
            assert!(matches!(
                LoopbackPorts.listen(port).await.err(),
                Some(LocalPortError::InUse(p)) if p == port
            ));
            drop(taken);
            if let Ok(listener) = LoopbackPorts.listen(port).await {
                return (port, listener);
            }
        }
        panic!("nenhuma porta pôde ser reaberta");
    }

    #[tokio::test]
    async fn answers_on_the_loopback_and_reports_a_busy_port() {
        let (port, mut listener) = listen_on_a_released_port().await;
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        client.write_all(b"oi").await.unwrap();
        let mut received = [0; 2];
        listener
            .accept()
            .await
            .read_exact(&mut received)
            .await
            .unwrap();
        assert_eq!(&received, b"oi");
    }
}
