//! Falhas ao iniciar. Ainda não há tela para mostrá-las, então elas aparecem em uma janela do
//! próprio sistema.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Com este argumento, o programa só mostra a mensagem que vem a seguir.
const SHOW_FAILURE: &str = "--mostrar-falha-ao-iniciar";
const TITLE: &str = "Não foi possível abrir o SSH Manager";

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
        .set_title(TITLE)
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
    let message = describe(reason, tauri::webview_version().is_ok());
    eprintln!("{TITLE}\n\n{message}");
    show(&message);
    std::process::exit(1);
}

fn describe(reason: &str, has_webview: bool) -> String {
    let mut message = if has_webview || cfg!(not(windows)) {
        let mut letters = reason.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        format!("{}{}.", first.unwrap_or_default(), letters.as_str())
    } else {
        "Falta o WebView2, que desenha a interface. Instale-o pelo site da Microsoft, ou use o \
         instalador do SSH Manager, que faz isso sozinho."
            .to_owned()
    };
    if let Some(folder) = LOGS.get() {
        message += &format!("\n\nOs detalhes foram gravados em:\n{}", folder.display());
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
        assert_eq!(describe("éter em falta", true), "Éter em falta.");
        let missing = describe("HRESULT 0x80070002", false);
        assert_eq!(missing.contains("WebView2"), cfg!(windows));
    }
}
