//! Como este computador aparece para quem quer se conectar a ele.

use std::net::IpAddr;

/// Endereço deste computador em uma rede.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub network: String,
    pub ip: IpAddr,
}

impl Address {
    /// `None` se outro computador não puder usá-lo: endereços internos, de máquinas virtuais e
    /// de contêineres.
    pub fn new(network: &str, ip: IpAddr) -> Option<Self> {
        let reachable = match ip {
            IpAddr::V4(v4) => !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified(),
            // Longos demais para digitar, e mudam com frequência. O IPv4 basta em casa.
            IpAddr::V6(_) => false,
        };
        (reachable && !is_virtual(network)).then(|| Self {
            network: network.to_owned(),
            ip,
        })
    }
}

fn is_virtual(network: &str) -> bool {
    let name = network.to_lowercase();
    let starts = [
        "docker", "br-", "veth", "virbr", "vmnet", "vboxnet", "lxc", "lxd", "podman", "cni",
    ];
    // `lo` é a rede interna, mas `Local…` pode ser um nome dado pelo usuário.
    let inside = ["vethernet", "virtualbox", "vmware", "loopback"];
    name == "lo"
        || starts.iter().any(|s| name.starts_with(s))
        || inside.iter().any(|s| name.contains(s))
}

/// O comando para entrar neste computador a partir de outro.
pub fn connect_command(user: &str, ip: IpAddr, port: u16) -> String {
    let port = match port {
        22 => String::new(),
        port => format!("-p {port} "),
    };
    if user.contains(char::is_whitespace) {
        format!("ssh {port}-l \"{user}\" {ip}")
    } else {
        format!("ssh {port}{user}@{ip}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_addresses_that_others_can_use() {
        let new = |network, ip: &str| Address::new(network, ip.parse().unwrap()).is_some();
        assert!(new("Ethernet", "192.168.1.10"));
        assert!(new("Radmin VPN", "26.1.2.3"));
        assert!(new("Local", "10.0.0.2"));
        assert!(new("tailscale0", "100.64.0.1"));
        assert!(!new("vEthernet (WSL (Hyper-V firewall))", "172.20.0.1"));
        assert!(!new("docker0", "172.17.0.1"));
        assert!(!new("lo", "127.0.0.1"));
        assert!(!new("Wi-Fi", "169.254.3.4"));
        assert!(!new("Wi-Fi", "fe80::1"));
    }

    #[test]
    fn writes_the_command() {
        let ip = "192.168.1.10".parse().unwrap();
        assert_eq!(connect_command("ana", ip, 22), "ssh ana@192.168.1.10");
        assert_eq!(
            connect_command("ana", ip, 2222),
            "ssh -p 2222 ana@192.168.1.10"
        );
        assert_eq!(
            connect_command("ana lima", ip, 22),
            "ssh -l \"ana lima\" 192.168.1.10"
        );
    }
}
