//! Falhas ao iniciar. Ainda não há tela para mostrá-las, então elas aparecem em uma janela do
//! próprio sistema.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Com este argumento, o programa só mostra a mensagem que vem a seguir.
const SHOW_FAILURE: &str = "--mostrar-falha-ao-iniciar";

/// Os ajustes podem ser justamente o que não abriu, então vale o idioma do sistema.
fn in_portuguese() -> bool {
    sys_locale::get_locale().is_some_and(|name| name.to_lowercase().starts_with("pt"))
}

fn title() -> &'static str {
    if in_portuguese() {
        "Não foi possível abrir o SSH Manager"
    } else {
        "SSH Manager could not open"
    }
}

static READY: AtomicBool = AtomicBool::new(false);
static LOGS: OnceLock<PathBuf> = OnceLock::new();

/// Mostra a mensagem pedida por outro processo, se for o caso.
pub fn shows_failure() -> bool {
    let mut arguments = std::env::args().skip(1);
    if arguments.next().as_deref() != Some(SHOW_FAILURE) {
        return false;
    }
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title())
        .set_description(arguments.next().unwrap_or_default())
        .show();
    true
}

/// Registra os pânicos e, enquanto a janela não abriu, avisa o usuário. O Tauri entra em pânico
/// quando não consegue criar a janela, em vez de devolver um erro.
pub fn watch() {
    std::panic::set_hook(Box::new(|panic| {
        let reason = panic
            .payload_as_str()
            .unwrap_or("motivo desconhecido")
            .to_owned();
        let place = panic.location().map(ToString::to_string);
        log::error!("pânico em {}: {reason}", place.unwrap_or_default());
        eprintln!("{panic}");
        if !READY.load(Ordering::Relaxed) {
            fail(&reason);
        }
    }));
}

/// Pasta citada nas mensagens, quando há onde registrar.
pub fn logging_to(folder: PathBuf) {
    let _ = LOGS.set(folder);
}

/// A janela abriu: daqui em diante, os erros aparecem dentro dela.
pub fn ready() {
    READY.store(true, Ordering::Relaxed);
}

/// Avisa que o aplicativo não abriu, e o encerra.
pub fn fail(reason: &str) -> ! {
    log::error!("não foi possível iniciar: {reason}");
    let message = describe(reason, tauri::webview_version().is_ok(), in_portuguese());
    eprintln!("{}\n\n{message}", title());
    show(&message);
    std::process::exit(1);
}

/// Os motivos mais prováveis. Os demais aparecem como vieram.
const REASONS: [(&str, &str); 5] = [
    (
        "não foi possível acessar os dados salvos",
        "could not access the saved data",
    ),
    (
        "os dados foram criados por uma versão mais nova do aplicativo",
        "the data was created by a newer version of the app",
    ),
    (
        "a pasta pessoal não foi encontrada",
        "the home folder was not found",
    ),
    (
        "a pasta de dados do usuário não foi encontrada",
        "the user data folder was not found",
    ),
    ("motivo desconhecido", "unknown reason"),
];

fn describe(reason: &str, has_webview: bool, portuguese: bool) -> String {
    let mut message = if has_webview || cfg!(not(windows)) {
        let reason = if portuguese {
            reason.to_owned()
        } else {
            let translate = |text: String, (from, to): &(&str, &str)| text.replace(from, to);
            REASONS.iter().fold(reason.to_owned(), translate)
        };
        let mut letters = reason.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        format!("{}{}.", first.unwrap_or_default(), letters.as_str())
    } else if portuguese {
        "Falta o WebView2, que desenha a interface. Instale-o pelo site da Microsoft, ou use o \
         instalador do SSH Manager, que faz isso sozinho."
            .to_owned()
    } else {
        "WebView2, which draws the interface, is missing. Install it from Microsoft's website, or \
         use the SSH Manager installer, which does it for you."
            .to_owned()
    };
    if let Some(folder) = LOGS.get() {
        let saved = if portuguese {
            "Os detalhes foram gravados em:"
        } else {
            "Details were written to:"
        };
        message += &format!("\n\n{saved}\n{}", folder.display());
    }
    message
}

/// Em outro processo: no Linux, a janela depende do laço de eventos que acabou de falhar.
fn show(message: &str) {
    // Sem um ambiente gráfico, a janela esperaria para sempre.
    let graphical = cfg!(windows)
        || ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()));
    if graphical && let Ok(program) = std::env::current_exe() {
        let _ = Command::new(program).args([SHOW_FAILURE, message]).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_the_reason() {
        assert_eq!(describe("éter em falta", true, true), "Éter em falta.");
        let stored = "não foi possível acessar os dados salvos: motivo desconhecido";
        let english = describe(stored, true, false);
        assert_eq!(english, "Could not access the saved data: unknown reason.");
        let missing = describe("HRESULT 0x80070002", false, true);
        assert_eq!(missing.contains("WebView2"), cfg!(windows));
    }
}
