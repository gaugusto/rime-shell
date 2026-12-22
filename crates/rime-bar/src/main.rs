//! rime-bar: barra modular do rime-shell para o niri.
//!
//! Uma barra (superfície layer-shell) por monitor; os módulos ficam em `modules/` e são
//! escolhidos e ordenados em `[layout]` do `.conf`.

mod app;
mod config;
mod modules;
mod niri;
mod notify;

use std::process::ExitCode;

use app::App;
use iced_layershell::settings::{LayerShellSettings, Settings as LayerSettings, StartMode};

pub const PROGRAM: &str = "rime-bar";
pub const DEFAULT_CONF: &str = include_str!("../rime-bar.conf");

fn help() -> String {
    let types: Vec<&str> = modules::TYPES.iter().map(|(t, _)| *t).collect();
    format!(
        "\
rime-bar: barra modular do rime-shell para o niri

USO:
    rime-bar [OPÇÕES]

Mostra uma barra em cada monitor (ou nos de `outputs` em [bar]). Os módulos e a ordem
ficam em [layout]; cada módulo é configurado na seção [module.NOME].

MÓDULOS DISPONÍVEIS:
    {}

CONFIGURAÇÃO:
    ~/.config/rime-bar/rime-bar.conf  (veja --print-default)

OUTRAS OPÇÕES:
    --next-theme    Troca para o próximo tema (em ordem alfabética, com volta), mostra
                    o nome numa notificação e sai
    --next-profile  Troca para o próximo perfil (em ordem alfabética, com volta), mostra
                    o nome numa notificação e sai

{}",
        types.join(", "),
        rime_core::cli::COMMON_HELP
    )
}

/// Resultado da troca (`--next-theme` ou `--next-profile`): imprime o nome, mostra a notificação
/// e sai. Sem notificação a troca já aconteceu: só avisa e sai com 0.
fn switch(result: Result<String, String>, kind: &notify::Kind) -> ExitCode {
    match result {
        Ok(name) => {
            println!("{name}");
            if let Err(e) = notify::notify(kind, &name) {
                eprintln!("{PROGRAM}: não foi possível mostrar a notificação: {e}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    // `--next-theme` e `--next-profile` são tratados antes do bootstrap: não carregam .conf nem
    // abrem a barra.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--next-theme"] {
        return switch(rime_core::theme::next_theme(), &notify::THEME);
    }
    if args == ["--next-profile"] {
        return switch(rime_core::profile::next_profile(), &notify::PROFILE);
    }
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    if let Some(arg) = startup.args.first() {
        eprintln!("{PROGRAM}: opção desconhecida: {arg} (veja --help)");
        return ExitCode::from(2);
    }
    let config = config::Config::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    // A recarga relê o mesmo `--config`, se ele foi dado.
    let custom = startup.flag_conf().map(std::path::Path::to_path_buf);
    // Avisos já impressos: a recarga das cores não os repete.
    let shown: std::collections::HashSet<String> = startup.diagnostics.messages().iter().cloned().collect();
    if let Some(code) = startup.finish() {
        return code;
    }

    let (font, font_size) = (config.bar.font, config.bar.font_size);
    // O iced pede uma função de boot reutilizável; a configuração é entregue uma vez só.
    let state = std::cell::RefCell::new(Some((config, custom, shown)));
    let boot = move || {
        let (config, custom, shown) = state.borrow_mut().take().expect("boot é chamado uma vez");
        App::new(config, custom, shown)
    };
    let result = iced_layershell::daemon(boot, App::namespace, App::update, App::view)
        .subscription(App::subscription)
        .style(|_, _| iced::theme::Style { background_color: iced::Color::TRANSPARENT, text_color: iced::Color::WHITE })
        .settings(LayerSettings {
            // Sem superfície inicial: as barras são criadas quando o niri informa os monitores.
            layer_settings: LayerShellSettings { start_mode: StartMode::Background, ..Default::default() },
            default_font: font,
            default_text_size: font_size.into(),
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
