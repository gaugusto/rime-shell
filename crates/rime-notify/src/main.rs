//! rime-notify: servidor de notificações do rime-shell.
//!
//! Implementa `org.freedesktop.Notifications` no D-Bus da sessão e mostra cada
//! notificação num popup em layer-shell, empilhados no canto configurado.

mod accent;
mod app;
mod dbus;
mod dnd;
mod history;
mod notification;
mod style;

use std::process::ExitCode;

use app::App;
use dbus::ServiceOptions;
use iced_layershell::settings::{LayerShellSettings, Settings as LayerSettings, StartMode};

pub const PROGRAM: &str = "rime-notify";
pub const DEFAULT_CONF: &str = include_str!("../rime-notify.conf");

fn help() -> String {
    format!(
        "\
rime-notify: servidor de notificações do rime-shell

USO:
    rime-notify [OPÇÕES]

Fornece org.freedesktop.Notifications no D-Bus da sessão. Só um programa pode fazer
isso por vez: desative as notificações de outro shell (ex.: DMS, mako, dunst) antes.

OPÇÕES:
        --replace         Toma o lugar do servidor de notificações atual, se ele permitir.

CENTRAL DE NOTIFICAÇÕES (comandos para o rime-notify que já está rodando):
        --toggle-center   Abre ou fecha a central (histórico das notificações).
        --open-center     Abre a central.
        --close-center    Fecha a central.
        --clear-history   Limpa o histórico e fecha todas as notificações.
        --toggle-dnd      Liga ou desliga o “não perturbe”.
        --dnd-on          Liga o “não perturbe”.
        --dnd-off         Desliga o “não perturbe”.

    Não perturbe: as notificações não aparecem como popup, só entram na central
    (as críticas aparecem, se [general] dnd-critical = true). Continua ligado depois
    de reiniciar.

    Na central: clique num item executa a ação padrão (se a notificação ainda estiver
    ativa), × remove o item, Esc ou clique fora do painel fecha.
    Atalho no niri:  Mod+N {{ spawn \"rime-notify\" \"--toggle-center\"; }}

MOUSE:
    clique esquerdo       Executa a ação padrão da notificação (se houver) e fecha
    clique direito/meio   Fecha
    passar o mouse        Pausa o tempo de expiração (pause-on-hover)

CONFIGURAÇÃO:
    ~/.config/rime-notify/rime-notify.conf  (veja --print-default)

{}",
        rime_core::cli::COMMON_HELP
    )
}

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let mut options = ServiceOptions { replace: false };
    let args = std::mem::take(&mut startup.args);
    // Comandos de controle: falam com a instância que está rodando e saem.
    if let Some(command) = args.first().and_then(|a| dbus::Command::from_arg(a)) {
        if args.len() > 1 {
            eprintln!("{PROGRAM}: {} não aceita outras opções", args[0]);
            return ExitCode::from(2);
        }
        return match dbus::send_command(command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{PROGRAM}: {e}");
                ExitCode::FAILURE
            }
        };
    }
    for arg in args {
        match arg.as_str() {
            "--replace" => options.replace = true,
            other => {
                eprintln!("{PROGRAM}: opção desconhecida: {other} (veja --help)");
                return ExitCode::from(2);
            }
        }
    }
    let settings = style::Settings::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    // Os avisos já impressos ficam para não repeti-los na recarga; o caminho do `.conf` (e o de
    // `--config`) serve para observar e recarregar a aparência.
    let warned = startup.diagnostics.messages().to_vec();
    let conf_path = startup.conf_path.clone();
    let custom = startup.flag_conf().map(std::path::Path::to_path_buf);
    if let Some(code) = startup.finish() {
        return code;
    }

    let default_font = settings.body.font;
    let boot = move || App::new(settings.clone(), options.clone(), warned.clone(), conf_path.clone(), custom.clone());
    let result = iced_layershell::daemon(boot, App::namespace, App::update, App::view)
        .subscription(App::subscription)
        .style(|_, _| iced::theme::Style { background_color: iced::Color::TRANSPARENT, text_color: iced::Color::WHITE })
        .settings(LayerSettings {
            // Sem superfície inicial: cada notificação cria a sua.
            layer_settings: LayerShellSettings { start_mode: StartMode::Background, ..Default::default() },
            default_font,
            ..Default::default()
        })
        .run();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
            ExitCode::FAILURE
        }
    }
}
