//! rime-lock: bloqueio de tela do rime-shell.
//!
//! Bloqueia a sessão pelo protocolo ext-session-lock-v1 (uma superfície por monitor) e
//! confere a senha pelo PAM. Se o programa travar ou for morto, o compositor mantém a
//! tela bloqueada: nada fica visível.

mod app;
mod background;
mod caps;
mod daemon;
mod pam;
mod secret;
mod style;

use std::io::{self, Write};
use std::process::ExitCode;

use app::App;

pub const PROGRAM: &str = "rime-lock";
pub const DEFAULT_CONF: &str = include_str!("../rime-lock.conf");

fn help() -> String {
    format!(
        "\
rime-lock: bloqueio de tela do rime-shell

USO:
    rime-lock [OPÇÕES]

Bloqueia a sessão em todos os monitores (protocolo ext-session-lock-v1) até a senha
do usuário ser confirmada pelo PAM (serviço em [general] pam-service).

OPÇÕES:
    -f, --daemonize       Volta ao terminal só depois que o compositor confirma o
                          bloqueio, e segue em segundo plano. Use antes de suspender.

TECLADO:
    Enter                 Confere a senha
    Esc, Ctrl+U           Apaga o que foi digitado
    Backspace             Apaga o último caractere (Ctrl+Backspace apaga tudo)

CONFIGURAÇÃO:
    ~/.config/rime-lock/rime-lock.conf  (veja --print-default)

{}",
        rime_core::cli::COMMON_HELP
    )
}

/// Marca o processo como não dumpável (`PR_SET_DUMPABLE`): o kernel não grava core dump
/// dele, e processos do mesmo usuário não conseguem ler sua memória por `ptrace` ou
/// `/proc/<pid>/mem`. Efeito colateral: `/proc/self/*` passa a pertencer a root; o
/// programa não lê esses arquivos.
fn impede_core_dump() -> io::Result<()> {
    // SAFETY: prctl sem ponteiros; os argumentos extras são ignorados para esta opção.
    let rc = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) };
    if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let mut daemonize = false;
    for arg in std::mem::take(&mut startup.args) {
        match arg.as_str() {
            "-f" | "--daemonize" => daemonize = true,
            other => {
                eprintln!("{PROGRAM}: opção desconhecida: {other} (veja --help)");
                return ExitCode::from(2);
            }
        }
    }
    let mut settings = style::Settings::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    // Fica fora de `from_conf` para os testes não dependerem do estado do rime-bg.
    if settings.rime_bg
        && let Some(path) = style::rime_bg_image()
    {
        settings.image = Some(path);
    }
    if let Some(code) = startup.finish() {
        return code;
    }

    // Antes de bloquear, garante que será possível desbloquear.
    if !pam::service_exists(&settings.pam_service) {
        eprintln!(
            "{PROGRAM}: serviço PAM não encontrado: {} (procurado em /etc/pam.d); a tela não foi bloqueada",
            settings.pam_service
        );
        return ExitCode::FAILURE;
    }
    let Some((user, full_name)) = pam::current_user() else {
        eprintln!("{PROGRAM}: não foi possível descobrir o usuário atual; a tela não foi bloqueada");
        return ExitCode::FAILURE;
    };

    // Antes de a senha existir: sem core dump e sem ptrace de outros processos do usuário
    // que leiam a memória. O fork do --daemonize herda a flag, então vale para o filho também.
    if let Err(e) = impede_core_dump() {
        eprintln!("{PROGRAM}: aviso: não foi possível impedir o core dump da senha: {e}");
    }

    // Antes de qualquer thread (o iced cria várias): dividir o processo só é seguro aqui.
    let notifier = if daemonize {
        match daemon::daemonize() {
            Ok(n) => Some(n),
            Err(e) => {
                eprintln!("{PROGRAM}: não foi possível ir para segundo plano: {e}; a tela não foi bloqueada");
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    iced_sessionlock::lock_events::on_locked(move || {
        if std::env::var_os("RIME_LOCK_DEBUG").is_some() {
            let _ = writeln!(std::io::stderr(), "rime-lock[debug] o compositor confirmou o bloqueio");
        }
        if let Some(n) = notifier {
            n.notify();
        }
    });
    // Recusado (ex.: outro bloqueador já ativo): sem isto, o programa ficaria parado sem tela.
    iced_sessionlock::lock_events::on_finished(|| {
        let _ = writeln!(
            std::io::stderr(),
            "{PROGRAM}: o compositor recusou ou encerrou o bloqueio (já há outra tela de bloqueio ativa?)"
        );
        std::process::exit(1);
    });

    // Não há campo de texto: dispensa a thread da área de transferência.
    iced_sessionlock::disable_clipboard();

    let default_font = settings.font;
    let background = settings.background;
    // Com a cópia pronta do rime-bg, a imagem já está decodificada no primeiro quadro;
    // com `from_path`, o iced só a decodifica ao desenhar, e o fundo aparece depois.
    // Com desfoque, a cópia é desfocada aqui (é rápido, sobre 1/16 dos pixels); sem ela,
    // a imagem original é decodificada e desfocada numa thread depois de abrir o bloqueio.
    let blur = settings.blur;
    let mut pending = None;
    let image = settings.image.as_ref().and_then(|path| match rime_core::wallpaper::read_lock_cache(path) {
        Some((w, h, rgba)) if blur > 0.0 => Some(background::blurred_timed(w, h, rgba, blur)),
        Some((w, h, rgba)) => Some(iced::widget::image::Handle::from_rgba(w, h, rgba)),
        None if blur > 0.0 => {
            pending = Some(path.clone());
            None
        }
        None => Some(iced::widget::image::Handle::from_path(path)),
    });
    let boot = move || {
        let app = App::new(settings.clone(), user.clone(), full_name.clone(), image.clone());
        let task = match pending.clone() {
            Some(path) => iced::Task::perform(background::load_blurred(path, blur), app::Message::Background),
            None => iced::Task::none(),
        };
        (app, task)
    };
    let result = iced_sessionlock::application(boot, App::update, App::view)
        .subscription(App::subscription)
        .style(move |_, _| iced::theme::Style { background_color: background, text_color: iced::Color::WHITE })
        .settings(iced_sessionlock::Settings { default_font, ..Default::default() })
        .run();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lê e restaura a flag do próprio processo de testes, para não afetar os outros testes.
    #[test]
    fn dumpable_is_cleared() {
        // SAFETY: consulta da flag; sem ponteiros.
        let antes = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) };
        impede_core_dump().expect("prctl");
        let depois = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) };
        if antes == 1 {
            unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 1 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong, 0 as libc::c_ulong) };
        }
        assert_eq!(depois, 0);
    }
}
