//! Tipos de arquivo, pela extensão, para escolher o programa que abre cada um.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileGroup {
    /// Textos, códigos e tudo o que não está nos outros grupos. Um `.svg` fica aqui, e não nas
    /// imagens: costuma abrir no navegador, que executaria o script que houver nele.
    Text,
    Image,
    Pdf,
    Media,
    Document,
}

impl FileGroup {
    pub const ALL: [Self; 5] = [
        Self::Text,
        Self::Image,
        Self::Pdf,
        Self::Media,
        Self::Document,
    ];

    /// Em [`Self::Text`], só as mais comuns: servem para achar os programas adequados.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Text => &["txt", "log", "md", "json", "xml", "conf", "py"],
            Self::Image => &[
                "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "avif", "heic",
            ],
            Self::Pdf => &["pdf"],
            Self::Media => &[
                "mp4", "mkv", "webm", "mov", "avi", "mp3", "wav", "flac", "ogg", "m4a", "opus",
            ],
            Self::Document => &[
                "docx", "xlsx", "pptx", "doc", "xls", "ppt", "odt", "ods", "odp", "rtf", "csv",
                "epub",
            ],
        }
    }

    pub fn of(name: &str) -> Self {
        let Some(extension) = extension(name) else {
            return Self::Text;
        };
        Self::ALL
            .into_iter()
            .find(|group| group.extensions().contains(&extension.as_str()))
            .unwrap_or(Self::Text)
    }

    /// Se o programa padrão do sistema pode abrir o arquivo. Em um `.bat` ou `.desktop` vindo de
    /// um servidor, abrir seria executar; por isso só valem formatos conhecidos, e nunca os do
    /// grupo de textos, onde caem os desconhecidos.
    pub fn opens_by_default(self) -> bool {
        self != Self::Text
    }
}

/// Em minúsculas e sem o ponto. `.bashrc` não tem extensão.
pub fn extension(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty() && !extension.is_empty()).then(|| extension.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_the_last_extension() {
        for (name, group) in [
            ("foto.PNG", FileGroup::Image),
            ("manual.pdf", FileGroup::Pdf),
            ("dados.tar.csv", FileGroup::Document),
            ("app.conf", FileGroup::Text),
            ("Dockerfile", FileGroup::Text),
            (".bashrc", FileGroup::Text),
            (".png", FileGroup::Text),
            ("foto.png.", FileGroup::Text),
            ("foto.png_", FileGroup::Text),
            ("foto.xyz", FileGroup::Text),
        ] {
            assert_eq!(FileGroup::of(name), group, "{name}");
        }
    }

    #[test]
    fn programs_and_scripts_are_never_run() {
        for extension in [
            "exe",
            "bat",
            "cmd",
            "com",
            "ps1",
            "vbs",
            "js",
            "jse",
            "wsf",
            "hta",
            "msi",
            "scr",
            "lnk",
            "url",
            "reg",
            "cpl",
            "jar",
            "sh",
            "desktop",
            "py",
            "appimage",
            "run",
            "html",
            "svg",
            "docm",
            "xlsm",
            "iso",
            "appref-ms",
            "library-ms",
        ] {
            let name = format!("foto.png.{extension}");
            assert!(!FileGroup::of(&name).opens_by_default(), "{name}");
        }
    }
}
