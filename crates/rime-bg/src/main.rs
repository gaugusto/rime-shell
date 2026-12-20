//! rime-bg: plano de fundo do rime-shell.
//!
//! Mostra uma imagem (ou as imagens de uma pasta, trocando de tempos em tempos) na camada
//! de fundo de cada monitor do niri. A configuração é relida sozinha quando muda.

mod app;
mod config;
mod niri;
mod source;

use std::path::PathBuf;
use std::process::ExitCode;

use app::App;
use iced_layershell::settings::{LayerShellSettings, Settings as LayerSettings, StartMode};

pub const PROGRAM: &str = "rime-bg";
pub const DEFAULT_CONF: &str = include_str!("../rime-bg.conf");

fn help() -> String {
    format!(
        "\
rime-bg: plano de fundo do rime-shell

USO:
    rime-bg [OPÇÕES]

Mostra a imagem de [background] image em cada monitor (ou a de [output.NOME]). Com uma
pasta, troca de imagem a cada `interval`. Para trocar o plano de fundo, edite o arquivo
de configuração e salve: ele é relido sozinho.

CONFIGURAÇÃO:
    ~/.config/rime-bg/rime-bg.conf  (veja --print-default)

{}",
        rime_core::cli::COMMON_HELP
    )
}

/// `-c`/`--config` da linha de comando (o rime-core já leu, mas o app relê o arquivo).
fn custom_config() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "-c" || a == "--config" {
            return args.next().map(PathBuf::from);
        }
        if let Some(p) = a.strip_prefix("--config=") {
            return Some(PathBuf::from(p));
        }
    }
    None
}

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    if let Some(arg) = startup.args.first() {
        eprintln!("{PROGRAM}: opção desconhecida: {arg} (veja --help)");
        return ExitCode::from(2);
    }
    let config = config::Config::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    if let Some(code) = startup.finish() {
        return code;
    }

    // O iced pede uma função de boot reutilizável; a configuração é entregue uma vez só.
    let state = std::cell::RefCell::new(Some((config, custom_config())));
    let boot = move || {
        let (config, custom) = state.borrow_mut().take().expect("boot é chamado uma vez");
        App::new(config, custom)
    };
    let result = iced_layershell::daemon(boot, App::namespace, App::update, App::view)
        .subscription(App::subscription)
        .style(|_, _| iced::theme::Style { background_color: iced::Color::TRANSPARENT, text_color: iced::Color::WHITE })
        .settings(LayerSettings {
            // Sem superfície inicial: as superfícies são criadas quando o niri informa os monitores.
            layer_settings: LayerShellSettings { start_mode: StartMode::Background, ..Default::default() },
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
