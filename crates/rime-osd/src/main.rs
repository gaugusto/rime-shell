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
mod volume;

use std::process::ExitCode;

use app::App;
use config::Settings;
use brightness::Target;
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

    // O caminho do `.conf` (e o de `--config`) serve para observar e recarregar a aparência.
    let conf_path = startup.conf_path.clone();
    let custom = startup.flag_conf().map(std::path::Path::to_path_buf);
    if let Some(code) = startup.finish() {
        return code;
    }

    let default_font = settings.window.font;
    let boot = move || App::new(settings.clone(), custom.clone(), conf_path.clone());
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
    let request = match parse_brightness(rest, step) {
        Ok(request) => request,
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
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

/// Argumentos de `brightness`: `--output NOME` ou `--all` escolhem o alvo (padrão: o monitor
/// com foco); depois, opcionalmente, um valor. Sem valor, lê o brilho do alvo.
fn parse_brightness(rest: &[String], step: i32) -> Result<Request, String> {
    let mut target: Option<Target> = None;
    let mut value: Option<&str> = None;
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        let new_target = match arg.as_str() {
            "--all" => Target::All,
            "--output" => {
                let name = args.next().ok_or("--output precisa do nome da saída (ex.: DP-2)")?;
                Target::Output(name.clone())
            }
            other => {
                if value.replace(other).is_some() {
                    return Err("brightness aceita um valor só: +5, -5, up, down ou 0 a 100".into());
                }
                continue;
            }
        };
        if target.replace(new_target).is_some() {
            return Err("use --all ou --output NOME, não os dois".into());
        }
    }
    let target = target.unwrap_or(Target::Focused);
    match value {
        None => Ok(Request::Get(target)),
        Some(v) => Ok(Request::Command(parse_value(v, step, target)?)),
    }
}

/// `up` e `down` usam o passo do `.conf`; `+5` e `-5` são passos; `40` é o valor absoluto
/// (0 a 100).
fn parse_value(value: &str, step: i32, target: Target) -> Result<dbus::Command, String> {
    let bad = || format!("valor inválido: {value} (use +5, -5, up, down ou 0 a 100)");
    match value {
        "up" => return Ok(dbus::Command::Step(step, target)),
        "down" => return Ok(dbus::Command::Step(-step, target)),
        _ => {}
    }
    if value.starts_with('+') || value.starts_with('-') {
        let delta: i32 = value.parse().map_err(|_| bad())?;
        return Ok(dbus::Command::Step(delta, target));
    }
    match value.parse::<u32>() {
        Ok(percent) if percent <= 100 => Ok(dbus::Command::Set(percent, target)),
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brightness::Target;
    use dbus::Command;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn values_are_steps_or_absolute() {
        assert_eq!(parse_value("+5", 5, Target::Focused), Ok(Command::Step(5, Target::Focused)));
        assert_eq!(parse_value("-5", 5, Target::Focused), Ok(Command::Step(-5, Target::Focused)));
        assert_eq!(parse_value("+0", 5, Target::Focused), Ok(Command::Step(0, Target::Focused)));
        assert_eq!(parse_value("up", 7, Target::All), Ok(Command::Step(7, Target::All)));
        assert_eq!(parse_value("down", 7, Target::All), Ok(Command::Step(-7, Target::All)));
        assert_eq!(parse_value("40", 5, Target::Focused), Ok(Command::Set(40, Target::Focused)));
        assert_eq!(parse_value("100", 5, Target::Focused), Ok(Command::Set(100, Target::Focused)));
        assert!(parse_value("150", 5, Target::Focused).is_err());
        assert!(parse_value("+x", 5, Target::Focused).is_err());
        assert!(parse_value("abc", 5, Target::Focused).is_err());
    }

    #[test]
    fn target_flags_and_value_in_any_order() {
        let out = Target::Output("DP-2".into());
        assert_eq!(parse_brightness(&args(&["+5"]), 5), Ok(Request::Command(Command::Step(5, Target::Focused))));
        assert_eq!(
            parse_brightness(&args(&["--output", "DP-2", "+5"]), 5),
            Ok(Request::Command(Command::Step(5, out.clone())))
        );
        assert_eq!(
            parse_brightness(&args(&["+5", "--output", "DP-2"]), 5),
            Ok(Request::Command(Command::Step(5, out.clone())))
        );
        assert_eq!(parse_brightness(&args(&["--all", "-5"]), 5), Ok(Request::Command(Command::Step(-5, Target::All))));
        assert_eq!(parse_brightness(&args(&["--all", "40"]), 5), Ok(Request::Command(Command::Set(40, Target::All))));
        assert_eq!(parse_brightness(&[], 5), Ok(Request::Get(Target::Focused)));
        assert_eq!(parse_brightness(&args(&["--output", "DP-1"]), 5), Ok(Request::Get(Target::Output("DP-1".into()))));
    }

    #[test]
    fn target_flag_errors() {
        assert!(parse_brightness(&args(&["--output"]), 5).is_err(), "falta o nome");
        assert!(parse_brightness(&args(&["--all", "--output", "DP-1"]), 5).is_err(), "dois alvos");
        assert!(parse_brightness(&args(&["+5", "40"]), 5).is_err(), "dois valores");
    }
}
