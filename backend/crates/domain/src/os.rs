/// Sistema de um host, usado para escolher o ícone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Ubuntu,
    Debian,
    RaspberryPi,
    Alpine,
    Fedora,
    RedHat,
    Arch,
    Suse,
    Linux,
    MacOs,
    FreeBsd,
    Windows,
    /// A identificação já foi tentada e não deu certo.
    Generic,
}

const NAMES: [(Os, &str); 13] = [
    (Os::Ubuntu, "ubuntu"),
    (Os::Debian, "debian"),
    (Os::RaspberryPi, "raspberrypi"),
    (Os::Alpine, "alpine"),
    (Os::Fedora, "fedora"),
    (Os::RedHat, "redhat"),
    (Os::Arch, "arch"),
    (Os::Suse, "suse"),
    (Os::Linux, "linux"),
    (Os::MacOs, "macos"),
    (Os::FreeBsd, "freebsd"),
    (Os::Windows, "windows"),
    (Os::Generic, "generic"),
];

impl Os {
    /// Comando que descreve o sistema em servidores Unix e, por `ver`, no Windows.
    pub const PROBE: &str = "cat /etc/os-release || uname -s || ver";

    pub fn name(self) -> &'static str {
        NAMES
            .iter()
            .find(|(os, _)| *os == self)
            .map_or("generic", |(_, name)| name)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        NAMES.iter().find(|(_, n)| *n == name).map(|(os, _)| *os)
    }

    /// O que se sabe pelo modo como o servidor se apresenta. Alguns sistemas põem nele o próprio
    /// nome, e os derivados, como o Zorin, o da base.
    pub fn from_software(software: &str) -> Option<Self> {
        let known = [
            ("OpenSSH_for_Windows", Self::Windows),
            (" Ubuntu-", Self::Ubuntu),
            (" Raspbian-", Self::RaspberryPi),
            (" Debian-", Self::Debian),
            (" FreeBSD-", Self::FreeBsd),
        ];
        let found = known.iter().find(|(name, _)| software.contains(name));
        found.map(|(_, os)| *os)
    }

    /// Interpreta a resposta de [`Os::PROBE`].
    pub fn detect(output: &str) -> Self {
        let field = |key: &str| {
            output.lines().find_map(|line| {
                let value = line.trim().strip_prefix(key)?.strip_prefix('=')?;
                Some(value.trim_matches(['"', '\'']).to_lowercase())
            })
        };
        if let Some(id) = field("ID") {
            // Distribuições derivadas, como o Zorin, informam a base em ID_LIKE.
            let like = field("ID_LIKE").unwrap_or_default();
            return std::iter::once(id.as_str())
                .chain(like.split_whitespace())
                .find_map(Self::from_release_id)
                .unwrap_or(Self::Linux);
        }
        match output.trim() {
            "Linux" => Self::Linux,
            "Darwin" => Self::MacOs,
            "FreeBSD" => Self::FreeBsd,
            text if text.contains("Microsoft Windows") => Self::Windows,
            _ => Self::Generic,
        }
    }

    fn from_release_id(id: &str) -> Option<Self> {
        Some(match id {
            "ubuntu" => Self::Ubuntu,
            "debian" => Self::Debian,
            "raspbian" => Self::RaspberryPi,
            "alpine" => Self::Alpine,
            "fedora" => Self::Fedora,
            "rhel" | "centos" | "rocky" | "almalinux" => Self::RedHat,
            "arch" => Self::Arch,
            "suse" | "opensuse" | "sles" => Self::Suse,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_servers_introduce_themselves() {
        for (software, expected) in [
            (
                "SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13.14",
                Some(Os::Ubuntu),
            ),
            ("SSH-2.0-OpenSSH_9.2p1 Debian-2+deb12u7", Some(Os::Debian)),
            (
                "SSH-2.0-OpenSSH_9.2p1 Raspbian-2+deb12u3",
                Some(Os::RaspberryPi),
            ),
            ("SSH-2.0-OpenSSH_9.7 FreeBSD-20240806", Some(Os::FreeBsd)),
            ("SSH-2.0-OpenSSH_for_Windows_9.5", Some(Os::Windows)),
            ("SSH-2.0-OpenSSH_10.0", None),
            ("", None),
        ] {
            assert_eq!(Os::from_software(software), expected, "{software}");
        }
    }

    #[test]
    fn detects_from_real_answers() {
        for (text, expected) in [
            ("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n", Os::Ubuntu),
            ("ID=zorin\nID_LIKE=\"ubuntu debian\"\n", Os::Ubuntu),
            ("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"", Os::RedHat),
            ("ID=nixos\n", Os::Linux),
            ("VERSION_ID=3.23\nID=alpine\r\n", Os::Alpine),
            ("Darwin\n", Os::MacOs),
            ("\r\nMicrosoft Windows [versão 10.0.26100]\r\n", Os::Windows),
            ("comando não permitido", Os::Generic),
            ("", Os::Generic),
        ] {
            assert_eq!(Os::detect(text), expected, "{text:?}");
        }
    }

    #[test]
    fn every_name_round_trips() {
        for (os, name) in NAMES {
            assert_eq!(Os::from_name(name), Some(os));
            assert_eq!(os.name(), name);
        }
    }
}
