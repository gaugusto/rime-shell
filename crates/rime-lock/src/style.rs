//! Configuração do rime-lock, montada a partir do `.conf` e da paleta compartilhada.

use std::path::PathBuf;
use std::time::Duration;

use chrono::format::{Item, StrftimeItems};
use chrono::Locale;
use iced::alignment::Horizontal;
use iced::{Color, Font, Shadow};
use rime_core::reader::Reader;
use rime_core::value::{Corners, Placement, Sides};
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

/// Texto com cor, tamanho e fonte (família e peso).
#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub color: Color,
    pub size: f32,
    pub font: Font,
}

/// Cartão atrás do conteúdo (`[panel]`); no padrão, transparente e sem espaço.
#[derive(Debug, Clone)]
pub struct PanelStyle {
    pub background: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: Corners,
    pub padding: Sides,
    pub shadow: Option<Shadow>,
}

#[derive(Debug, Clone)]
pub struct InputStyle {
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub placeholder_text: String,
    pub background: Color,
    pub foreground: Color,
    pub placeholder: Color,
    pub border: Color,
    pub border_focus: Color,
    pub border_checking: Color,
    pub border_error: Color,
    pub feedback: Duration,
    pub shake: Duration,
    pub shake_distance: f32,
    pub border_width: f32,
    pub radius: Corners,
    pub shadow: Option<Shadow>,
    /// Alinhamento do texto e das bolinhas dentro do campo.
    pub align: Horizontal,
    /// Espaço interno dos lados; `None` = metade da altura (o padrão).
    pub padding: Option<f32>,
    /// Bolinha da senha; `None` = 60% do tamanho do texto (o padrão).
    pub dot_size: Option<f32>,
    /// Espaço entre as bolinhas; `None` = 60% do tamanho de uma bolinha.
    pub dot_spacing: Option<f32>,
    /// Canto das bolinhas; `None` = círculo (metade do tamanho).
    pub dot_radius: Option<f32>,
    /// Cor das bolinhas; `None` = `foreground`.
    pub dot_color: Option<Color>,
    /// Quanto a bolinha nova cresce no salto (0 = sem salto de tamanho).
    pub feedback_scale: f32,
    /// `false` esconde o campo enquanto ele está vazio e ocioso (o espaço fica reservado).
    pub show_when_empty: bool,
}

#[derive(Debug, Clone)]
pub struct MessageStyle {
    pub size: f32,
    /// Espaço entre a linha de erro e a de Caps Lock.
    pub line_gap: f32,
    pub font: Font,
    pub color: Color,
    pub error: Color,
    pub warning: Color,
    pub checking_text: String,
    pub caps_lock_text: String,
    pub wrong_text: String,
    /// Caixa reservada para as mensagens; `None` = 1,5 × a largura do campo, e 4,2 × o tamanho.
    pub box_width: Option<f32>,
    pub box_height: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub pam_service: String,
    pub locale: Locale,
    /// Fonte do programa (`[general] font`); os textos com `font` próprio partem dela.
    pub font: Font,
    pub show_clock: bool,
    pub show_date: bool,
    pub show_user: bool,
    pub show_caps_lock: bool,
    pub clock_format: String,
    pub date_format: String,
    pub spacing: f32,
    /// Espaço entre o relógio e a data (o espaço entre as outras partes é `spacing`).
    pub clock_date_spacing: f32,
    pub position: Placement,
    /// Afastamento da borda da tela (cima, direita, baixo, esquerda); vale nos lados encostados.
    pub margin: Sides,
    pub background: Color,
    /// Usa a imagem que o rime-bg está mostrando (ver [`rime_bg_image`]).
    pub rime_bg: bool,
    /// Imagem de `[background] image`, já conferida.
    pub image: Option<PathBuf>,
    pub dim: f32,
    /// Cor do escurecimento sobre a imagem (padrão: preto).
    pub dim_color: Color,
    /// Desfoque da imagem, em pixels da tela (0 desliga).
    pub blur: f32,
    pub panel: PanelStyle,
    pub clock: TextStyle,
    /// Altura de linha do relógio (fator, ex.: 1.0); `None` = a padrão do iced (1,3).
    pub clock_line_height: Option<f32>,
    pub date: TextStyle,
    pub user: TextStyle,
    pub input: InputStyle,
    pub message: MessageStyle,
}

/// Fonte de um texto: `font` da seção (vazio = `base`, a do programa) e `font-weight` dela.
fn text_font(r: &mut Reader, section: &str, base: Font, weight_default: u16) -> Font {
    let weight = r.font_weight(section, "font-weight", weight_default);
    let family = match r.string(section, "font") {
        Some(name) => iced_ext::font(Some(&name)),
        None => base,
    };
    Font { weight: iced_ext::weight(weight), ..family }
}

/// Texto livre do `.conf` (vazio vale como vazio).
fn text_value(r: &Reader, section: &str, key: &str, fallback: &str) -> String {
    r.conf.get(section, key).unwrap_or(fallback).to_string()
}

impl Settings {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let fg = Color::WHITE;
        let font = iced_ext::font(r.string("general", "font").as_deref());
        let format = |r: &mut Reader, key: &str, fallback: &str| -> String {
            r.conf
                .parse_with("general", key, r.diag, |v| validate_format(v).map(|_| v.to_string()))
                .unwrap_or_else(|| fallback.to_string())
        };
        let locale = r
            .conf
            .parse_with("general", "locale", r.diag, |v| {
                if v.trim().is_empty() { Ok(system_locale()) } else { parse_locale(v) }
            })
            .unwrap_or_else(system_locale);

        let image = r.string("background", "image").and_then(|p| {
            let path = rime_core::paths::expand_home(&p);
            if path.is_file() {
                Some(path)
            } else {
                let origin = r.conf.entry("background", "image").map(|e| e.origin.to_string()).unwrap_or_default();
                r.diag.warn(format!("{origin}: [background] image = {p}: arquivo não encontrado; usando só a cor"));
                None
            }
        });

        let position = r.placement("general", "position", Placement::Center);
        let margin = r.sides("general", "margin", Sides::default());

        let panel = PanelStyle {
            background: r.color_opt("panel", "background").map(Color::from).unwrap_or(Color::TRANSPARENT),
            border: r.color_opt("panel", "border").map(Color::from).unwrap_or(Color::TRANSPARENT),
            border_width: r.length("panel", "border-width", 0.0),
            radius: r.corners("panel", "radius", Corners::default()),
            padding: r.sides("panel", "padding", Sides::default()),
            shadow: r.shadow("panel").map(Shadow::from),
        };

        let clock = TextStyle {
            color: r.color_opt("clock", "color").map(Color::from).unwrap_or(fg),
            size: r.length("clock", "font-size", 72.0).max(6.0),
            font: text_font(&mut r, "clock", font, 400),
        };
        let clock_line_height = r
            .conf
            .parse_with("clock", "line-height", r.diag, |v| {
                if v.trim().is_empty() {
                    return Ok(None);
                }
                v.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0).map(Some).ok_or_else(|| "use um fator positivo (ex.: 1.2) ou vazio".to_string())
            })
            .flatten();
        let date = TextStyle {
            color: r.color_opt("date", "color").map(Color::from).unwrap_or(fg),
            size: r.length("date", "font-size", 18.0).max(6.0),
            font: text_font(&mut r, "date", font, 400),
        };
        let user = TextStyle {
            color: r.color_opt("user", "color").map(Color::from).unwrap_or(fg),
            size: r.length("user", "font-size", 16.0).max(6.0),
            font: text_font(&mut r, "user", font, 400),
        };

        let border = r.color_opt("input", "border").map(Color::from).unwrap_or(fg);
        let input = InputStyle {
            width: r.length("input", "width", 320.0).max(80.0),
            height: r.length("input", "height", 44.0).max(16.0),
            font_size: r.length("input", "font-size", 16.0).max(6.0),
            placeholder_text: text_value(&r, "input", "placeholder-text", ""),
            background: r.color_opt("input", "background").map(Color::from).unwrap_or(Color::BLACK),
            foreground: r.color_opt("input", "foreground").map(Color::from).unwrap_or(fg),
            placeholder: r.color_opt("input", "placeholder").map(Color::from).unwrap_or(fg),
            border,
            border_focus: r.color_opt("input", "border-focus").map(Color::from).unwrap_or(border),
            border_checking: r.color_opt("input", "border-checking").map(Color::from).unwrap_or(border),
            border_error: r.color_opt("input", "border-error").map(Color::from).unwrap_or(border),
            feedback: r.duration("input", "feedback", Duration::from_millis(250)),
            shake: r.duration("input", "shake", Duration::from_millis(450)),
            shake_distance: r.length("input", "shake-distance", 12.0),
            border_width: r.length("input", "border-width", 2.0),
            radius: r.corners("input", "radius", Corners { top_left: 0.0, top_right: 0.0, bottom_right: 0.0, bottom_left: 0.0 }),
            shadow: r.shadow("input").map(Shadow::from),
            align: r.choice("input", "alignment", &HORIZONTAL, Horizontal::Center),
            padding: r.length_opt("input", "padding").map(|v| v.max(0.0)),
            dot_size: r.length_opt("input", "dot-size").map(|v| v.max(1.0)),
            dot_spacing: r.length_opt("input", "dot-spacing").map(|v| v.max(0.0)),
            dot_radius: r.length_opt("input", "dot-radius").map(|v| v.max(0.0)),
            dot_color: r.color_opt("input", "dot-color").map(Color::from),
            feedback_scale: r.number("input", "feedback-scale", 0.0..=3.0, 0.8),
            show_when_empty: r.boolean("input", "show-input-when-empty", true),
        };

        let message = MessageStyle {
            size: r.length("message", "font-size", 14.0).max(6.0),
            line_gap: r.length("message", "line-gap", 4.0).max(0.0),
            font: text_font(&mut r, "message", font, 400),
            color: r.color_opt("message", "color").map(Color::from).unwrap_or(fg),
            error: r.color_opt("message", "error").map(Color::from).unwrap_or(fg),
            warning: r.color_opt("message", "warning").map(Color::from).unwrap_or(fg),
            checking_text: text_value(&r, "message", "checking-text", "Verificando…"),
            caps_lock_text: text_value(&r, "message", "caps-lock-text", "Caps Lock ativado"),
            wrong_text: text_value(&r, "message", "wrong-text", "Senha incorreta"),
            box_width: r.length_opt("message", "box-width"),
            box_height: r.length_opt("message", "box-height"),
        };

        Self {
            pam_service: r.string("general", "pam-service").unwrap_or_else(|| "login".into()),
            locale,
            font,
            show_clock: r.boolean("general", "show-clock", true),
            show_date: r.boolean("general", "show-date", true),
            show_user: r.boolean("general", "show-user", true),
            show_caps_lock: r.boolean("general", "show-caps-lock", true),
            clock_format: format(&mut r, "clock-format", "%H:%M"),
            date_format: format(&mut r, "date-format", "%A, %d de %B"),
            spacing: r.length("general", "spacing", 16.0),
            clock_date_spacing: r.length("general", "clock-date-spacing", 16.0),
            position,
            margin,
            background: r.color_opt("background", "color").map(Color::from).unwrap_or(Color::BLACK),
            rime_bg: r.boolean("background", "rime-bg", true),
            image,
            dim: r.number("background", "dim", 0.0..=1.0, 0.4),
            dim_color: r.color_opt("background", "dim-color").map(Color::from).unwrap_or(Color::BLACK),
            blur: r.number("background", "blur", 0.0..=200.0, 0.0),
            panel,
            clock,
            clock_line_height,
            date,
            user,
            input,
            message,
        }
    }
}

const HORIZONTAL: [(&str, Horizontal); 3] =
    [("left", Horizontal::Left), ("center", Horizontal::Center), ("right", Horizontal::Right)];

/// Relógio em linhas: `\n` (dois caracteres no `.conf`) vira quebra de linha. Sem ele, o texto
/// fica como está.
pub fn clock_lines(text: &str) -> String {
    text.replace("\\n", "\n")
}

/// Imagem que o rime-bg está mostrando: a do primeiro monitor (em ordem de nome) cujo
/// arquivo ainda existe.
pub fn rime_bg_image() -> Option<PathBuf> {
    rime_core::wallpaper::read_current().into_iter().map(|(_, path)| path).find(|p| p.is_file())
}

/// Formato inválido faria o chrono entrar em pânico na hora de desenhar; aqui vira aviso.
fn validate_format(format: &str) -> Result<(), String> {
    if StrftimeItems::new(format).any(|item| matches!(item, Item::Error)) {
        Err(format!("formato de data inválido: {format:?}"))
    } else {
        Ok(())
    }
}

fn parse_locale(name: &str) -> Result<Locale, String> {
    let base = name.trim().split(['.', '@']).next().unwrap_or("");
    Locale::try_from(base).map_err(|_| format!("locale desconhecido: {name} (ex.: pt_BR, en_US)"))
}

/// Locale das variáveis de ambiente (LC_ALL, LC_TIME, LANG), ou POSIX.
fn system_locale() -> Locale {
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
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str) -> (Settings, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let user = Conf::parse(user, "user", &mut d);
        user.warn_unknown_against(&conf, &mut d);
        conf.merge(user);
        (Settings::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn default_conf_is_clean() {
        let (s, d) = build("[general]\nlocale = pt_BR\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.pam_service, "login");
        assert_eq!(s.background, Color::from_rgb8(0x24, 0x28, 0x3b));
        assert_eq!(s.input.border_error, Color::from_rgb8(0xf7, 0x76, 0x8e));
        assert_eq!(s.input.border_focus, Color::from_rgb8(0x7a, 0xa2, 0xf7));
        assert_eq!(s.clock.size, 72.0);
        assert_eq!(s.input.placeholder_text, "Senha");
        assert_eq!(s.input.feedback, Duration::from_millis(250));
        assert_eq!(s.input.shake, Duration::from_millis(450));
        assert_eq!(s.message.warning, Color::from_rgb8(0xe0, 0xaf, 0x68));
        assert!(s.show_caps_lock);
        assert_eq!(s.locale, Locale::pt_BR);
        assert!(s.image.is_none());
        assert!(s.rime_bg);
        assert_eq!(s.blur, 0.0);
        assert_eq!(s.position, Placement::Center);
        assert_eq!(s.margin, Sides::default());
        assert_eq!(s.clock_date_spacing, 16.0);
        assert_eq!(s.dim_color, Color::BLACK);
        assert_eq!(s.input.radius.top_left, 10.0);
        assert_eq!(s.input.radius.bottom_right, 10.0);
        assert_eq!(s.input.align, Horizontal::Center);
        assert_eq!(s.input.padding, None);
        assert_eq!(s.input.dot_size, None);
        assert_eq!(s.input.feedback_scale, 0.8);
        assert!(s.input.show_when_empty);
        assert_eq!(s.message.checking_text, "Verificando…");
        assert_eq!(s.message.caps_lock_text, "Caps Lock ativado");
        assert_eq!(s.message.wrong_text, "Senha incorreta");
        assert_eq!(s.message.box_width, None);
        assert_eq!(s.panel.background, Color::TRANSPARENT);
        assert!(s.panel.shadow.is_none());
        assert_eq!(s.clock.font.weight, iced_ext::weight(300));
    }

    #[test]
    fn new_keys_are_read() {
        let (s, d) = build(
            "[general]\nlocale = pt_BR\nposition = bottom-right\nmargin = 10 20\nclock-date-spacing = 4\n\
             [background]\ndim-color = surface\n\
             [panel]\nbackground = surface 50%\nradius = 6\npadding = 4 8\nshadow = background\n\
             [clock]\nfont = Serif\nfont-weight = bold\nline-height = 1.2\n\
             [input]\nalignment = left\npadding = 5\ndot-size = 7\nshow-input-when-empty = false\nradius = 1 2 3 4\n\
             [message]\nbox-height = 90\nwrong-text = Tente de novo\nline-gap = 6\n",
        );
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.position, Placement::BottomRight);
        assert_eq!(s.margin, Sides { top: 10.0, right: 20.0, bottom: 10.0, left: 20.0 });
        assert_eq!(s.clock_date_spacing, 4.0);
        assert_eq!(s.dim_color, Color::from_rgb8(0x1f, 0x23, 0x35));
        assert!(s.panel.background.a < 1.0);
        assert_eq!(s.panel.radius.top_left, 6.0);
        assert_eq!(s.panel.padding.left, 8.0);
        assert!(s.panel.shadow.is_some());
        assert_eq!(s.clock.font.weight, iced_ext::weight(700));
        assert_eq!(s.input.align, Horizontal::Left);
        assert_eq!(s.input.padding, Some(5.0));
        assert_eq!(s.input.dot_size, Some(7.0));
        assert!(!s.input.show_when_empty);
        assert_eq!(s.input.radius.bottom_left, 4.0);
        assert_eq!(s.message.box_height, Some(90.0));
        assert_eq!(s.message.wrong_text, "Tente de novo");
        assert_eq!(s.message.line_gap, 6.0);
        assert_eq!(s.clock_line_height, Some(1.2));
    }

    #[test]
    fn invalid_values_warn_and_keep_defaults() {
        let (s, d) = build(
            "[general]\nclock-format = %Q\nposition = meio\n[background]\ndim = 3\nimage = /nao/existe.png\n[input]\nborder = #fff\nalignment = justo\n",
        );
        assert_eq!(d.messages().len(), 6, "{:?}", d.messages());
        assert_eq!(s.clock_format, "%H:%M");
        assert_eq!(s.position, Placement::Center);
        assert_eq!(s.dim, 0.4);
        assert!(s.image.is_none());
        assert_eq!(s.input.border, Color::from_rgb8(0x3d, 0x59, 0xa1));
        assert_eq!(s.input.align, Horizontal::Center);
    }

    #[test]
    fn clock_format_breaks_lines_on_literal_backslash_n() {
        assert_eq!(clock_lines("09\\n15"), "09\n15");
        assert_eq!(clock_lines("09:15"), "09:15");
    }
}
