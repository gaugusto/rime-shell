//! Aparência do rime-calendar, montada a partir do `.conf` e da paleta compartilhada.

use iced::font::Weight;
use iced::Color;
use rime_core::{value, Conf, Diagnostics, Palette};

/// Texto e cores de um bloco (rótulo pequeno, título, rodapé).
#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub size: f32,
    pub color: Color,
}

#[derive(Debug, Clone)]
pub struct Style {
    pub background: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: f32,
    pub padding: f32,
    pub spacing: f32,
    pub font_family: Option<String>,

    /// Título (mês e ano) e botões ‹ › e Hoje.
    pub header_size: f32,
    pub header_weight: Weight,
    pub header_foreground: Color,
    pub hover_background: Color,
    pub header_radius: f32,

    pub weekday: TextStyle,

    /// Lado da célula do dia (são quadradas).
    pub cell: f32,
    pub day_size: f32,
    pub day_radius: f32,
    pub foreground: Color,
    pub muted: Color,
    pub weekend: Color,
    pub today_foreground: Color,
    pub today_background: Color,

    /// Coluna de números de semana.
    pub week_size: f32,
    pub week_width: f32,
    pub week_color: Color,

    pub footer: TextStyle,
}

/// Leitor tipado sobre o `.conf`: valores inválidos geram aviso e usam o padrão.
struct Reader<'a> {
    conf: &'a Conf,
    palette: &'a Palette,
    diag: &'a mut Diagnostics,
}

impl Reader<'_> {
    fn color(&mut self, section: &str, key: &str, fallback: Color) -> Color {
        let palette = self.palette;
        self.conf.parse_with(section, key, self.diag, |v| palette.resolve(v)).map(Into::into).unwrap_or(fallback)
    }

    fn length(&mut self, section: &str, key: &str, fallback: f32) -> f32 {
        self.conf.parse_with(section, key, self.diag, value::length).unwrap_or(fallback)
    }

    fn weight(&mut self, section: &str, key: &str, fallback: Weight) -> Weight {
        self.conf.parse_with(section, key, self.diag, |v| value::font_weight(v).map(weight)).unwrap_or(fallback)
    }
}

/// Converte o peso numérico (100 a 900) do `value` para o peso do iced.
fn weight(n: u16) -> Weight {
    match n {
        100 => Weight::Thin,
        200 => Weight::ExtraLight,
        300 => Weight::Light,
        400 => Weight::Normal,
        500 => Weight::Medium,
        600 => Weight::Semibold,
        700 => Weight::Bold,
        800 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

impl Style {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader { conf, palette, diag };
        let fg = Color::WHITE;
        let font_family = conf.get("window", "font").map(str::trim).filter(|f| !f.is_empty()).map(String::from);

        Self {
            background: r.color("window", "background", Color::BLACK),
            border: r.color("window", "border", fg),
            border_width: r.length("window", "border-width", 1.0),
            radius: r.length("window", "radius", 12.0),
            padding: r.length("window", "padding", 12.0),
            spacing: r.length("window", "spacing", 8.0),
            font_family,

            header_size: r.length("header", "font-size", 15.0),
            header_weight: r.weight("header", "font-weight", Weight::Semibold),
            header_foreground: r.color("header", "header-foreground", fg),
            hover_background: r.color("header", "hover-background", fg),
            header_radius: r.length("header", "radius", 8.0),

            weekday: TextStyle {
                size: r.length("weekdays", "font-size", 11.0),
                color: r.color("weekdays", "muted", fg),
            },

            cell: r.length("days", "size", 34.0),
            day_size: r.length("days", "font-size", 13.0),
            day_radius: r.length("days", "radius", 8.0),
            foreground: r.color("days", "foreground", fg),
            muted: r.color("days", "muted", fg),
            weekend: r.color("days", "weekend-foreground", fg),
            today_foreground: r.color("today", "today-foreground", Color::BLACK),
            today_background: r.color("today", "today-background", fg),

            week_size: r.length("week-numbers", "font-size", 11.0),
            week_width: r.length("week-numbers", "width", 28.0),
            week_color: r.color("week-numbers", "muted", fg),

            footer: TextStyle {
                size: r.length("footer", "font-size", 11.0),
                color: r.color("footer", "muted", fg),
            },
        }
    }
}
