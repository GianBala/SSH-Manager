//! Leitura do arquivo `~/.ssh/config`, no que interessa para importar hosts.

use crate::pattern::matches_any;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigHost {
    pub alias: String,
    pub address: String,
    pub port: u16,
    pub user: Option<String>,
    /// Caminhos como escritos no arquivo, por ordem de preferência.
    pub identity_files: Vec<String>,
    /// Usa `ProxyJump` ou `ProxyCommand`, que o aplicativo não oferece.
    pub needs_proxy: bool,
}

struct Block {
    patterns: Vec<String>,
    options: Vec<(String, String)>,
}

/// Lista os hosts com nome próprio. Padrões como `Host *` só fornecem valores.
pub fn parse(text: &str) -> Vec<ConfigHost> {
    let mut blocks = vec![Block {
        patterns: vec!["*".into()],
        options: Vec::new(),
    }];
    for line in text.lines() {
        let Some((key, value)) = split_option(line) else {
            continue;
        };
        match key.as_str() {
            "host" => blocks.push(Block {
                patterns: words(&value),
                options: Vec::new(),
            }),
            // As condições de `Match` dependem do momento da conexão; só `all` é certa.
            "match" => blocks.push(Block {
                patterns: if value.eq_ignore_ascii_case("all") {
                    vec!["*".into()]
                } else {
                    Vec::new()
                },
                options: Vec::new(),
            }),
            _ => {
                if let Some(block) = blocks.last_mut() {
                    block.options.push((key, value));
                }
            }
        }
    }

    let mut hosts: Vec<ConfigHost> = Vec::new();
    for alias in blocks.iter().flat_map(|b| &b.patterns) {
        if alias.contains(['*', '?', '!']) || hosts.iter().any(|h| h.alias == *alias) {
            continue;
        }
        hosts.push(resolve(alias, &blocks));
    }
    hosts
}

/// Entradas que citam uma chave, com o nome que têm no arquivo. `*` é o que vale para todas.
pub fn citing(text: &str, is_key: impl Fn(&str) -> bool) -> Vec<String> {
    let mut entry = "*".to_owned();
    let mut found = Vec::new();
    for (key, value) in text.lines().filter_map(split_option) {
        match key.as_str() {
            "host" => entry = value,
            "match" => entry = format!("Match {value}"),
            "identityfile" if !found.contains(&entry) => {
                // Com um agente, o arquivo pode apontar para a parte pública.
                let file = words(&value).into_iter().next().unwrap_or_default();
                if is_key(file.strip_suffix(".pub").unwrap_or(&file)) {
                    found.push(entry.clone());
                }
            }
            _ => {}
        }
    }
    found
}

/// Como no OpenSSH, vale o primeiro valor encontrado para cada opção.
fn resolve(alias: &str, blocks: &[Block]) -> ConfigHost {
    let options: Vec<&(String, String)> = blocks
        .iter()
        .filter(|b| matches_any(b.patterns.iter().map(String::as_str), alias))
        .flat_map(|b| &b.options)
        .collect();
    let all = |key: &str| {
        options
            .iter()
            .filter(move |(k, _)| k == key)
            .map(|(_, v)| words(v).into_iter().next().unwrap_or_default())
            .collect::<Vec<_>>()
    };
    let first = |key: &str| all(key).into_iter().next();
    let proxied = |key: &str| first(key).is_some_and(|v| !v.eq_ignore_ascii_case("none"));
    ConfigHost {
        alias: alias.to_owned(),
        address: first("hostname").map_or_else(|| alias.to_owned(), |h| h.replace("%h", alias)),
        port: first("port").and_then(|p| p.parse().ok()).unwrap_or(22),
        user: first("user"),
        identity_files: all("identityfile"),
        needs_proxy: proxied("proxyjump") || proxied("proxycommand"),
    }
}

/// Separa `Opção valor` ou `Opção=valor`, com a opção em minúsculas.
pub fn split_option(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let rest = line[end..].trim_start();
    let value = rest.strip_prefix('=').unwrap_or(rest).trim();
    (!value.is_empty()).then(|| (line[..end].to_lowercase(), value.to_owned()))
}

/// Separa por espaços, respeitando aspas.
pub fn words(value: &str) -> Vec<String> {
    let (mut found, mut current, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in value.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    found.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            c => {
                current.push(c);
                any = true;
            }
        }
    }
    if any {
        found.push(current);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hosts_with_defaults_from_patterns() {
        let hosts = parse(
            "# comentário\nHost web web2\n  HostName=%h.exemplo.com\n  Port 2222\n\n\
             Host antigo\n\tUser root\n\tProxyJump porta\n\tIdentityFile \"~/.ssh/chave velha\"\n\n\
             Host *\n  User deploy\n  IdentityFile ~/.ssh/id_ed25519\n  Port 22\n",
        );
        let names: Vec<_> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, ["web", "web2", "antigo"]);
        assert_eq!(hosts[1].address, "web2.exemplo.com");
        assert_eq!(
            (hosts[0].port, hosts[0].user.as_deref()),
            (2222, Some("deploy"))
        );
        assert_eq!(hosts[0].identity_files, ["~/.ssh/id_ed25519"]);
        assert_eq!((hosts[2].address.as_str(), hosts[2].port), ("antigo", 22));
        assert_eq!(hosts[2].user.as_deref(), Some("root"));
        assert_eq!(
            hosts[2].identity_files,
            ["~/.ssh/chave velha", "~/.ssh/id_ed25519"]
        );
        assert!(hosts[2].needs_proxy && !hosts[0].needs_proxy);
    }

    #[test]
    fn finds_who_cites_a_key() {
        let text = "IdentityFile ~/.ssh/geral\nHost web web2\n IdentityFile ~/.ssh/geral\n\
             IdentityFile=\"~/.ssh/geral\"\nHost outro\n IdentityFile ~/.ssh/outra\n\
             # IdentityFile ~/.ssh/geral\nMatch user git\n IdentityFile ~/.ssh/geral.pub\n";
        let citing = |name: &str| citing(text, |file| file == format!("~/.ssh/{name}"));
        assert_eq!(citing("geral"), ["*", "web web2", "Match user git"]);
        assert_eq!(citing("outra"), ["outro"]);
        assert!(citing("nenhuma").is_empty());
    }

    #[test]
    fn options_inside_match_do_not_leak_into_hosts() {
        let hosts = parse("Host a\n User x\nMatch user y\n Port 99\n User z\n");
        assert_eq!(hosts.len(), 1);
        assert_eq!((hosts[0].port, hosts[0].user.as_deref()), (22, Some("x")));
    }

    #[test]
    fn tolerates_strange_input() {
        assert!(parse("Host\nHost *\n=\n\"\nPort").is_empty());
        assert!(parse("").is_empty());
    }
}
