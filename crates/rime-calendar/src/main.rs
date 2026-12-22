//! rime-calendar: calendário mensal em layer-shell, com instância única (alterna pelo D-Bus).

mod app;
mod calendar;
mod config;
mod dbus;
mod style;
mod time;

use std::process::ExitCode;

use app::App;
use config::Config;
use rime_core::instance::Claim;
use style::Style;

pub const PROGRAM: &str = "rime-calendar";
pub const DEFAULT_CONF: &str = include_str!("../rime-calendar.conf");

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &config::help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let args = std::mem::take(&mut startup.args);
    let cfg = match config::parse(args, &startup.conf, &mut startup.diagnostics) {
        Ok(cfg) => cfg,
        Err(err) => {
            startup.diagnostics.flush();
            eprintln!("{PROGRAM}: {err} (veja --help)");
            return ExitCode::from(2);
        }
    };
    let style = Style::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    if let Some(code) = startup.finish() {
        return code;
    }

    // Instância única: se já há um calendário aberto, ele é fechado e este processo sai.
    let (remote_tx, remote_rx) = tokio::sync::mpsc::unbounded_channel();
    let (claim_tx, claim_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || dbus::claim(claim_tx, remote_tx));
    let claim = claim_rx.recv().unwrap_or(Claim::Unavailable("a conexão D-Bus terminou".into()));
    match claim {
        Claim::Owned => rime_core::instance::keep_receiver(remote_rx),
        Claim::Forwarded => return ExitCode::SUCCESS,
        Claim::Unavailable(err) => {
            eprintln!("{PROGRAM}: sem D-Bus da sessão ({err}); abre sem alternar pelo atalho");
        }
        Claim::Failed(err) => {
            eprintln!("{PROGRAM}: {err}");
            return ExitCode::FAILURE;
        }
    }

    match run_gui(cfg, style) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{PROGRAM}: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_gui(cfg: Config, style: Style) -> Result<(), iced_layershell::Error> {
    use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
    use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};

    // Com --output, a superfície só aparece no monitor pedido; senão, no monitor ativo.
    let start_mode = match &cfg.output {
        Some(name) => StartMode::TargetScreen(name.clone()),
        None => StartMode::Active,
    };
    // Cobre o monitor inteiro (inclusive a barra, por exclusive_zone -1), acima de tudo, com
    // o teclado. O painel é desenhado por cima, e um clique fora dele fecha.
    let layer_settings = LayerShellSettings {
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        layer: Layer::Overlay,
        exclusive_zone: -1,
        size: Some((0, 0)),
        margin: (0, 0, 0, 0),
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        start_mode,
        events_transparent: false,
    };

    let font = app::base_font(&style);
    let text_color = style.days.foreground;
    let boot = move || App::new(cfg.clone(), style.clone());
    iced_layershell::application(boot, PROGRAM, App::update, App::view)
        .subscription(App::subscription)
        .style(move |_, _| iced::theme::Style { background_color: iced::Color::TRANSPARENT, text_color })
        .settings(Settings { layer_settings, default_font: font, ..Default::default() })
        .run()
}
