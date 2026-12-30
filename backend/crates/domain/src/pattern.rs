/// Compara um nome com um padrão do OpenSSH, em que `*` vale qualquer trecho e `?` um caractere.
pub(crate) fn glob(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j) = (0, 0);
    // Última posição de `*` e até onde ele já foi esticado.
    let mut star: Option<(usize, usize)> = None;
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            i += 1;
            j += 1;
        } else if let Some((at, matched)) = star {
            star = Some((at, matched + 1));
            i = at + 1;
            j = matched + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Aplica uma lista de padrões. Um padrão negado com `!` que combine exclui o nome.
pub fn matches_any<'a>(patterns: impl IntoIterator<Item = &'a str>, text: &str) -> bool {
    let mut found = false;
    for pattern in patterns {
        match pattern.strip_prefix('!') {
            Some(negated) if glob(negated, text) => return false,
            None if glob(pattern, text) => found = true,
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_openssh_patterns() {
        for (pattern, text, expected) in [
            ("web", "web", true),
            ("web", "web2", false),
            ("*", "", true),
            ("*.exemplo.com", "a.b.exemplo.com", true),
            ("*.exemplo.com", "exemplo.com", false),
            ("10.0.?.1", "10.0.7.1", true),
            ("a*b*c", "aXXbYYc", true),
            ("a*b*c", "aXXbYY", false),
        ] {
            assert_eq!(matches_any([pattern], text), expected, "{pattern} {text}");
        }
        assert!(!matches_any(["*", "!web"], "web"));
        assert!(!matches_any(["!web"], "outro"));
    }
}
