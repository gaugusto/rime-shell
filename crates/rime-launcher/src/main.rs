//! rime-launcher: launcher de aplicativos do rime-shell, com modo dmenu.

mod app;
mod config;
mod desktop;
mod history;
mod search;
mod style;

use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

use app::{App, Outcome, Source, OUTCOME};
use config::Config;
use style::Style;

pub const PROGRAM: &str = "rime-launcher";
pub const DEFAULT_CONF: &str = include_str!("../rime-launcher.conf");

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &config::help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let argv0 = std::env::args().next().unwrap_or_default();
    let args = std::mem::take(&mut startup.args);
    let cfg = match config::parse(&argv0, args, &startup.conf, &mut startup.diagnostics) {
        Ok(cfg) => cfg,
        Err(err) => {
            startup.diagnostics.flush();
            eprintln!("{PROGRAM}: {err} (veja --help)");
            return ExitCode::from(2);
        }
    };
    let theme = Style::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    if let Some(code) = startup.finish() {
        return code;
    }

    let source = if cfg.dmenu {
        match read_stdin_lines() {
            Ok(lines) => Source::Lines(lines),
            Err(err) => {
                eprintln!("{PROGRAM}: erro lendo a entrada padrão: {err}");
                return ExitCode::from(2);
            }
        }
    } else {
        Source::Apps(desktop::load_entries())
    };

    // No dmenu, a janela encolhe quando há menos linhas do que as pedidas (uma linha tem
    // `columns` opções na grade).
    let mut cfg = cfg;
    if let Source::Lines(lines) = &source {
        cfg.lines = cfg.lines.min(lines.len().div_ceil(theme.list.columns).max(1));
    }

    if let Err(err) = run_gui(cfg, theme, source) {
        eprintln!("{PROGRAM}: {err}");
        return ExitCode::from(2);
    }

    match OUTCOME.get() {
        Some(Outcome::Print(line)) => {
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "{line}");
            ExitCode::SUCCESS
        }
        Some(Outcome::Launch(entry)) => {
            history::record(&entry.id);
            match desktop::launch(entry) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("{PROGRAM}: não foi possível abrir {}: {err}", entry.name);
                    ExitCode::FAILURE
                }
            }
        }
        // Cancelado: o dmenu clássico sai com código 1.
        None => ExitCode::FAILURE,
    }
}

fn read_stdin_lines() -> io::Result<Vec<String>> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Ok(Vec::new());
    }
    let mut bytes = Vec::new();
    stdin.lock().read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .filter(|l| !l.is_empty())
        .collect())
}

fn run_gui(cfg: Config, theme: Style, source: Source) -> Result<(), iced_layershell::Error> {
    use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
    use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};

    let usage = if cfg.dmenu { Default::default() } else { history::load() };
    let font = app::base_font(&theme);
    let text_color: iced::Color = theme.input.color;

    // Cobre o monitor com foco inteiro, inclusive a barra (exclusive_zone -1), acima de
    // tudo (overlay), e fica com o teclado enquanto estiver aberto.
    let layer_settings = LayerShellSettings {
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        layer: Layer::Overlay,
        exclusive_zone: -1,
        size: Some((0, 0)),
        margin: (0, 0, 0, 0),
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        start_mode: StartMode::Active,
        events_transparent: false,
    };

    // O boot do iced recebe uma closure `Fn`; a fonte de dados é entregue uma única vez.
    let source = std::sync::Mutex::new(Some(source));
    let boot = move || {
        let src = source.lock().unwrap().take().unwrap_or(Source::Lines(Vec::new()));
        App::new(cfg.clone(), theme.clone(), src, &usage)
    };

    iced_layershell::application(boot, PROGRAM, App::update, App::view)
        .subscription(App::subscription)
        .style(move |_, _| iced::theme::Style { background_color: iced::Color::TRANSPARENT, text_color })
        .settings(Settings { layer_settings, default_font: font, ..Default::default() })
        .run()
}
