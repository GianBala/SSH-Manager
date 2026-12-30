//! Arquivos `.desktop`, que descrevem os programas no Linux.

use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    exec: String,
    pub types: Vec<String>,
    /// Programa que precisa existir para o atalho valer.
    pub needs: Option<String>,
    /// O usuário ou o sistema o escondeu dos menus.
    pub hidden: bool,
    /// Roda dentro de um terminal, que o SSH Manager não abre para ele.
    pub terminal: bool,
}

/// `languages` vai da preferida para a menos preferida, como `pt_BR` e `pt`.
pub fn parse(text: &str, languages: &[String]) -> Option<DesktopEntry> {
    let mut entry = DesktopEntry::default();
    let mut inside = false;
    let mut best = usize::MAX;
    let mut application = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let (key, value) = (key.trim_end(), value.trim_start());
        match key {
            "Type" => application = value == "Application",
            "Exec" => entry.exec = value.to_owned(),
            "TryExec" => entry.needs = Some(value.to_owned()),
            "MimeType" => {
                let types = value.split(';').filter(|t| !t.is_empty());
                entry.types = types.map(str::to_owned).collect();
            }
            "NoDisplay" | "Hidden" => entry.hidden |= value == "true",
            "Terminal" => entry.terminal = value == "true",
            "Name" if best == usize::MAX => entry.name = value.to_owned(),
            _ => {
                let language = key.strip_prefix("Name[").and_then(|k| k.strip_suffix(']'));
                let rank = language.and_then(|l| languages.iter().position(|w| w == l));
                if let Some(rank) = rank.filter(|r| *r < best) {
                    best = rank;
                    entry.name = value.to_owned();
                }
            }
        }
    }
    (application && !entry.name.is_empty() && !entry.exec.is_empty()).then_some(entry)
}

impl DesktopEntry {
    pub fn takes_files(&self) -> bool {
        ["%f", "%F", "%u", "%U"]
            .iter()
            .any(|code| self.exec.contains(code))
    }

    /// Comando que abre `file`, já separado em argumentos, sem passar por um shell.
    pub fn command(&self, file: &Path, source: &Path) -> Vec<String> {
        let file = file.to_string_lossy();
        let mut arguments = Vec::new();
        for word in split(&self.exec) {
            match word.as_str() {
                "%i" => {}
                "%F" | "%U" => arguments.push(file.clone().into_owned()),
                _ => arguments.push(fill(&word, &file, &self.name, source)),
            }
        }
        if !self.takes_files() {
            arguments.push(file.into_owned());
        }
        arguments
    }

    /// Primeiro programa do comando.
    pub fn program(&self) -> Option<String> {
        split(&self.exec).into_iter().next()
    }
}

fn fill(word: &str, file: &str, name: &str, source: &Path) -> String {
    let mut result = String::new();
    let mut letters = word.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            result.push(letter);
            continue;
        }
        match letters.next() {
            Some('f' | 'F' | 'u' | 'U') => result += file,
            Some('c') => result += name,
            Some('k') => result += &source.to_string_lossy(),
            Some('%') => result.push('%'),
            // Códigos antigos, que a especificação manda ignorar.
            _ => {}
        }
    }
    result
}

/// Separa por espaços, respeitando aspas e barras invertidas.
fn split(exec: &str) -> Vec<String> {
    // Primeiro o escape do próprio arquivo, em que `\\` vale uma barra.
    let exec = exec.replace("\\\\", "\\");
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut letters = exec.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(letters.next()),
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(exec: &str) -> Vec<String> {
        let text = format!("[Desktop Entry]\nType=Application\nName=X\nExec={exec}\n");
        let entry = parse(&text, &[]).unwrap();
        entry.command(Path::new("/a b/foto 1.png"), Path::new("/x.desktop"))
    }

    #[test]
    fn reads_what_matters() {
        let text = "# comentário\n[Desktop Entry]\nType=Application\nName=Image Viewer\n\
                    Name[pt]=Visualizador\nName[pt_BR]=Visualizador de imagens\nName[de]=Bild\n\
                    Exec=eog %U\nMimeType=image/png;image/jpeg;\nTerminal=false\n\
                    [Desktop Action novo]\nName=Outra janela\nExec=eog -n\n";
        let languages = ["pt_BR".to_owned(), "pt".to_owned()];
        let entry = parse(text, &languages).unwrap();
        assert_eq!(entry.name, "Visualizador de imagens");
        assert_eq!(entry.types, ["image/png", "image/jpeg"]);
        assert_eq!(entry.program().as_deref(), Some("eog"));
        assert!(entry.takes_files() && !entry.hidden && !entry.terminal);
        assert_eq!(parse(text, &[]).unwrap().name, "Image Viewer");
        assert_eq!(
            parse("[Desktop Entry]\nType=Link\nName=x\nExec=y", &[]),
            None
        );
    }

    #[test]
    fn the_file_is_always_a_single_argument() {
        let file = "/a b/foto 1.png";
        assert_eq!(command("gimp-2.10 %U"), ["gimp-2.10", file]);
        assert_eq!(command("code"), ["code", file]);
        assert_eq!(
            command("\"/opt/Meu App/app\" --arquivo=%f"),
            ["/opt/Meu App/app", "--arquivo=/a b/foto 1.png"]
        );
        assert_eq!(
            command("env A=1 app -i %i -t %c 100%% %u"),
            ["env", "A=1", "app", "-i", "-t", "X", "100%", file]
        );
        assert_eq!(
            command(r#"app "a \\"b\\" \\\\c" %f"#),
            ["app", r#"a "b" \c"#, file]
        );
    }

    #[test]
    fn keeps_the_markers_of_flatpak() {
        let exec = "/usr/bin/flatpak run --branch=stable --command=gimp --file-forwarding \
                    org.gimp.GIMP @@u %U @@";
        let words = command(exec);
        assert_eq!(&words[words.len() - 3..], ["@@u", "/a b/foto 1.png", "@@"]);
    }
}
