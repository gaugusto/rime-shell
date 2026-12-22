//! Opções do rime-calendar: `[general]` do `.conf`, sobrescrito pela linha de comando.

use chrono::{Locale, Weekday};
use rime_core::value::{self, Sides};
use rime_core::{Conf, Diagnostics};

pub fn help() -> String {
    format!(
        "\
rime-calendar: calendário mensal em layer-shell

USO:
    rime-calendar [OPÇÕES]

O calendário abre no mês atual. Se já houver uma instância aberta (por exemplo, quando o
mesmo atalho é usado de novo), ela é fechada: um atalho serve para abrir e fechar.

OPÇÕES:
        --output NOME    Mostra no monitor NOME (padrão: o monitor ativo).

TECLAS:
    ←/→, PgUp/PgDn, h/l       Mês anterior / seguinte
    ↑/↓                       Ano anterior / seguinte
    Home, t                   Volta ao mês atual (também pelo título ou pelo botão Hoje)
    Esc, q                    Fecha (um clique fora do painel também fecha)

CONFIGURAÇÃO:
    ~/.config/rime-calendar/rime-calendar.conf  (veja --print-default)

{}",
        rime_core::cli::COMMON_HELP
    )
}

/// Posição do painel na superfície de tela cheia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Position {
    pub fn parse(v: &str) -> Result<Self, String> {
        Ok(match v.trim().to_ascii_lowercase().as_str() {
            "top-left" => Self::TopLeft,
            "top" => Self::Top,
            "top-right" => Self::TopRight,
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            "bottom-left" => Self::BottomLeft,
            "bottom" => Self::Bottom,
            "bottom-right" => Self::BottomRight,
            _ => {
                return Err("posição desconhecida (use top-left, top, top-right, left, center, right, \
                     bottom-left, bottom ou bottom-right)"
                    .into());
            }
        })
    }

    /// Encostado no topo: a margem vertical afasta do topo.
    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::Top | Self::TopRight)
    }

    /// Encostado na base: a margem vertical afasta da base.
    pub fn is_bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::Bottom | Self::BottomRight)
    }

    /// Encostado na esquerda: a margem horizontal afasta da esquerda.
    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::Left | Self::BottomLeft)
    }

    /// Encostado na direita: a margem horizontal afasta da direita.
    pub fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::Right | Self::BottomRight)
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub first_weekday: Weekday,
    pub week_numbers: bool,
    pub locale: Locale,
    pub position: Position,
    /// Afastamento da borda da tela (cima, direita, baixo, esquerda); só vale nos lados em que o
    /// painel encosta.
    pub margin: Sides,
    /// Monitor pedido com `--output`; sem ele, o monitor ativo.
    pub output: Option<String>,
}

/// `args` são as opções específicas (as comuns já foram tratadas pelo rime-core).
pub fn parse(args: Vec<String>, conf: &Conf, diag: &mut Diagnostics) -> Result<Config, String> {
    let first_weekday = conf
        .parse_with("general", "first-weekday", diag, |v| match v.trim().to_ascii_lowercase().as_str() {
            "monday" => Ok(Weekday::Mon),
            "sunday" => Ok(Weekday::Sun),
            _ => Err("use monday ou sunday".into()),
        })
        .unwrap_or(Weekday::Mon);
    let week_numbers = conf.parse_with("general", "week-numbers", diag, value::boolean).unwrap_or(false);
    let locale = conf
        .parse_with("general", "locale", diag, |v| {
            if v.trim().is_empty() { Ok(system_locale()) } else { parse_locale(v) }
        })
        .unwrap_or_else(system_locale);
    let position = conf.parse_with("general", "position", diag, Position::parse).unwrap_or(Position::Top);
    let margin = conf
        .parse_with("general", "margin", diag, value::sides)
        .unwrap_or(Sides { top: 36.0, right: 0.0, bottom: 36.0, left: 0.0 });

    let mut output = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--output" => output = Some(args.next().ok_or("--output precisa do nome do monitor")?),
            other => return Err(format!("opção desconhecida: {other}")),
        }
    }

    Ok(Config { first_weekday, week_numbers, locale, position, margin, output })
}

/// Aceita `pt_BR`, `pt_BR.UTF-8` ou `pt_BR@euro`.
pub fn parse_locale(name: &str) -> Result<Locale, String> {
    let base = name.trim().split(['.', '@']).next().unwrap_or("");
    Locale::try_from(base).map_err(|_| format!("locale desconhecido: {name} (ex.: pt_BR, en_US)"))
}

/// Locale das variáveis de ambiente (LC_ALL, LC_TIME, LANG), ou POSIX.
pub fn system_locale() -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty())
        .and_then(|v| parse_locale(&v).ok())
        .unwrap_or(Locale::POSIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(conf_text: &str, args: &[&str]) -> (Config, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse(conf_text, "user", &mut d));
        let cfg = parse(args.iter().map(|s| s.to_string()).collect(), &conf, &mut d).unwrap();
        (cfg, d)
    }

    #[test]
    fn defaults() {
        let (c, d) = run("", &[]);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(c.first_weekday, Weekday::Mon);
        assert!(!c.week_numbers);
        assert_eq!(c.position, Position::Top);
        assert_eq!(c.margin, Sides { top: 36.0, right: 0.0, bottom: 36.0, left: 0.0 });
        assert_eq!(c.output, None);
    }

    #[test]
    fn conf_values_and_output() {
        let (c, d) = run(
            "[general]\nfirst-weekday = sunday\nweek-numbers = true\nlocale = pt_BR\nposition = top-right\nmargin = 8 12\n",
            &["--output", "DP-1"],
        );
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(c.first_weekday, Weekday::Sun);
        assert!(c.week_numbers);
        assert_eq!(c.locale, Locale::pt_BR);
        assert_eq!(c.position, Position::TopRight);
        assert_eq!(c.margin, Sides { top: 8.0, right: 12.0, bottom: 8.0, left: 12.0 });
        let (m, _) = run("[general]\nmargin = 1 2 3 4\n", &[]);
        assert_eq!(m.margin, Sides { top: 1.0, right: 2.0, bottom: 3.0, left: 4.0 });
        assert_eq!(c.output.as_deref(), Some("DP-1"));
    }

    #[test]
    fn invalid_values_warn_and_fall_back() {
        let (c, d) = run("[general]\nfirst-weekday = quinta\nposition = meio\nlocale = xx_YY\n", &[]);
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
        assert_eq!(c.first_weekday, Weekday::Mon);
        assert_eq!(c.position, Position::Top);
    }

    #[test]
    fn unknown_option_and_missing_value() {
        let mut d = Diagnostics::new("t");
        let conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        assert!(parse(vec!["--xyz".into()], &conf, &mut d).is_err());
        assert!(parse(vec!["--output".into()], &conf, &mut d).is_err());
    }

    #[test]
    fn locales() {
        assert_eq!(parse_locale("pt_BR.UTF-8").unwrap(), Locale::pt_BR);
        assert!(parse_locale("xx_YY").is_err());
    }

    #[test]
    fn position_sides() {
        assert!(Position::TopLeft.is_top() && Position::TopLeft.is_left());
        assert!(!Position::Center.is_top() && !Position::Center.is_left());
        assert!(Position::BottomRight.is_bottom() && Position::BottomRight.is_right());
    }
}
