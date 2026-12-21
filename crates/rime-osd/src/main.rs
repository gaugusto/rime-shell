//! rime-osd: indicador temporário (ícone, barra e porcentagem) do volume e do brilho.
//!
//! Sem argumentos, é o daemon: acompanha o sink padrão do PulseAudio/PipeWire e expõe
//! `org.rimeshell.Osd` no D-Bus da sessão. Com `brightness`, é só cliente desse daemon.

mod app;
mod brightness;
mod config;
mod ddc;
mod dbus;
mod icons;
mod monitors;
mod niri;
mod volume;

use std::process::ExitCode;

use app::App;
use config::Settings;
use dbus::Request;
use iced::Color;
use iced_layershell::settings::{LayerShellSettings, Settings as LayerSettings, StartMode};

pub const PROGRAM: &str = "rime-osd";
pub const DEFAULT_CONF: &str = include_str!("../rime-osd.conf");

fn help() -> String {
    format!(
        "\
rime-osd: OSD de volume e brilho do rime-shell

USO:
    rime-osd                       Roda o daemon (serviço do systemd do usuário).
    rime-osd brightness +5         Sobe o brilho 5% (também -5).
    rime-osd brightness 40         Vai para 40%.
    rime-osd brightness            Mostra o brilho atual.
    rime-osd --probe               Lista barramento DDC/CI, saída e brilho (só leitura).

O volume é acompanhado sozinho (qualquer mudança no sink padrão mostra o OSD). Os comandos
de brilho falam com o daemon que está rodando; sem ele, saem com erro.

Atalhos sugeridos no niri (binds {{ }}):
    XF86MonBrightnessUp   {{ spawn \"rime-osd\" \"brightness\" \"+5\"; }}
    XF86MonBrightnessDown {{ spawn \"rime-osd\" \"brightness\" \"-5\"; }}

{}",
        rime_core::cli::COMMON_HELP
    )
}

fn main() -> ExitCode {
    let mut startup = match rime_core::bootstrap(PROGRAM, env!("CARGO_PKG_VERSION"), &help(), DEFAULT_CONF) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let args = std::mem::take(&mut startup.args);
    let settings = Settings::from_conf(&startup.conf, &startup.palette, &mut startup.diagnostics);
    match args.first().map(String::as_str) {
        None => {}
        Some("brightness") => return brightness_cli(&args[1..], settings.brightness.step),
        Some("--probe") if args.len() == 1 => return monitors::probe(),
        Some(other) => {
            eprintln!("{PROGRAM}: opção desconhecida: {other} (veja --help)");
            return ExitCode::from(2);
        }
    }

    let conf = startup.conf.clone();
    if let Some(code) = startup.finish() {
        return code;
    }

    let default_font = settings.window.font;
    let boot = move || App::new(settings.clone(), conf.clone());
    let result = iced_layershell::daemon(boot, App::namespace, App::update, App::view)
        .subscription(App::subscription)
        .style(|_, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: Color::WHITE })
        .settings(LayerSettings {
            // Sem superfície até o primeiro aviso: o OSD cria a sua ao mostrar.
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

/// `rime-osd brightness …`: envia o pedido ao daemon e sai. `step` é o passo do `.conf`
/// (usado por `up` e `down`).
fn brightness_cli(rest: &[String], step: i32) -> ExitCode {
    let request = match rest {
        [] => Request::Get,
        [value] => match parse_brightness(value, step) {
            Ok(request) => request,
            Err(e) => {
                eprintln!("{PROGRAM}: {e}");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("{PROGRAM}: brightness aceita um valor: +5, -5 ou 40 (veja --help)");
            return ExitCode::from(2);
        }
    };
    match dbus::call(request) {
        Ok(Some(value)) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `up` e `down` usam o passo do `.conf`; `+5` e `-5` são passos; `40` é o valor absoluto
/// (0 a 100).
fn parse_brightness(value: &str, step: i32) -> Result<Request, String> {
    match value {
        "up" => return Ok(Request::Command(dbus::Command::Step(step))),
        "down" => return Ok(Request::Command(dbus::Command::Step(-step))),
        _ => {}
    }
    let relative = value.starts_with('+') || value.starts_with('-');
    if relative {
        let delta: i32 = value.parse().map_err(|_| format!("valor inválido: {value} (use +5, -5 ou 0 a 100)"))?;
        return Ok(Request::Command(dbus::Command::Step(delta)));
    }
    match value.parse::<u32>() {
        Ok(percent) if percent <= 100 => Ok(Request::Command(dbus::Command::Set(percent))),
        _ => Err(format!("valor inválido: {value} (use +5, -5 ou 0 a 100)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::Command;

    #[test]
    fn brightness_arguments() {
        assert_eq!(parse_brightness("+5", 5), Ok(Request::Command(Command::Step(5))));
        assert_eq!(parse_brightness("-5", 5), Ok(Request::Command(Command::Step(-5))));
        assert_eq!(parse_brightness("+0", 5), Ok(Request::Command(Command::Step(0))));
        assert_eq!(parse_brightness("40", 5), Ok(Request::Command(Command::Set(40))));
        assert_eq!(parse_brightness("100", 5), Ok(Request::Command(Command::Set(100))));
        assert!(parse_brightness("150", 5).is_err());
        assert!(parse_brightness("+x", 5).is_err());
        assert!(parse_brightness("abc", 5).is_err());
        assert_eq!(parse_brightness("up", 7), Ok(Request::Command(Command::Step(7))));
        assert_eq!(parse_brightness("down", 7), Ok(Request::Command(Command::Step(-7))));
    }
}
