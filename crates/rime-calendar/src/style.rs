//! Aparência do rime-calendar, montada a partir do `.conf` e da paleta compartilhada.

use iced::alignment::Horizontal;
use iced::{Color, Font, Shadow};
use rime_core::reader::Reader;
use rime_core::value::{Corners, Sides};
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

use crate::time;

/// Padrão do horário no painel "hoje" (também o padrão do `.conf`).
pub const DEFAULT_TIME_FORMAT: &str = "%H:%M";

/// Texto com fonte (família e peso), tamanho e cor.
#[derive(Debug, Clone)]
pub struct TextStyle {
    pub font: Font,
    pub size: f32,
    pub color: Color,
}

/// Onde o painel "hoje" fica em relação à grade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelPosition {
    Left,
    Right,
    Top,
}

#[derive(Debug, Clone)]
pub struct HeaderStyle {
    /// `false` esconde a linha inteira (título e botões).
    pub show: bool,
    /// Botões ‹ e › nas pontas do título.
    pub show_buttons: bool,
    /// Alinhamento do título (o botão do título ocupa a linha toda).
    pub align: Horizontal,
    pub month_format: String,
    pub prev_text: String,
    pub next_text: String,
    pub nav_padding: Sides,
    pub title_padding: Sides,
    /// Título e botões: tamanho, cor (`header-foreground`) e fonte.
    pub text: TextStyle,
    pub hover_background: Color,
    pub radius: f32,
}

#[derive(Debug, Clone)]
pub struct WeekdaysStyle {
    pub show: bool,
    pub format: String,
    pub text: TextStyle,
}

#[derive(Debug, Clone)]
pub struct DaysStyle {
    /// Tamanho da célula do dia (retangular): largura e altura.
    pub cell_width: f32,
    pub cell_height: f32,
    /// Espaço entre as células, na horizontal e na vertical.
    pub spacing: f32,
    pub font: Font,
    pub size: f32,
    pub foreground: Color,
    pub muted: Color,
    pub weekend: Color,
    pub weekend_background: Option<Color>,
    /// Fundo do dia com o cursor em cima (no dia de hoje, vira um anel em volta).
    pub hover_background: Color,
    pub radius: f32,
    /// `false` deixa vazio o espaço dos dias de meses vizinhos.
    pub show_other_months: bool,
}

#[derive(Debug, Clone)]
pub struct TodayStyle {
    pub foreground: Color,
    pub background: Color,
    pub font: Font,
    pub radius: f32,
    /// Borda fixa do dia de hoje (cor vazia = nenhuma).
    pub border: Color,
    pub border_width: f32,
    /// Espessura do anel que aparece com o cursor em cima do dia de hoje.
    pub ring_width: f32,
}

#[derive(Debug, Clone)]
pub struct WeekStyle {
    pub width: f32,
    /// Números de semana: `color` é `muted`.
    pub text: TextStyle,
}

/// Painel lateral (ou acima da grade) com o dia de hoje.
#[derive(Debug, Clone)]
pub struct TodayPanelStyle {
    pub position: PanelPosition,
    /// Largura do painel à esquerda ou à direita (acima da grade ocupa a largura dela).
    pub width: f32,
    /// Espaço entre o painel e a grade; o divisor fica no meio.
    pub spacing: f32,
    pub background: Color,
    pub radius: Corners,
    pub padding: Sides,
    pub divider: Color,
    /// Espessura do divisor; 0 não desenha a linha (o espaço fica).
    pub divider_width: f32,
    pub show_day: bool,
    pub show_weekday: bool,
    pub show_month: bool,
    pub day: TextStyle,
    pub weekday_format: String,
    pub weekday: TextStyle,
    pub month_format: String,
    pub month: TextStyle,
    /// Formato do horário (strftime do chrono); `None` esconde a linha do horário.
    pub time_format: Option<String>,
    pub time: TextStyle,
    /// Espaço entre a linha de "Mês Ano" e o horário.
    pub time_gap: f32,
}

#[derive(Debug, Clone)]
pub struct FooterStyle {
    pub show: bool,
    /// Espaço interno do botão "Hoje".
    pub today_padding: Sides,
    pub today_text: String,
    pub hint: String,
    pub text: TextStyle,
}

#[derive(Debug, Clone)]
pub struct Style {
    /// Fonte do programa (`[window] font`).
    pub font: Font,
    pub background: Color,
    /// Véu sobre a tela inteira, atrás do painel (transparente = nenhum).
    pub veil: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: Corners,
    pub padding: Sides,
    pub shadow: Option<Shadow>,
    pub spacing: f32,
    pub header: HeaderStyle,
    pub weekdays: WeekdaysStyle,
    pub days: DaysStyle,
    pub today: TodayStyle,
    pub week: WeekStyle,
    /// `None` com `[today-panel] show = false`.
    pub today_panel: Option<TodayPanelStyle>,
    pub footer: FooterStyle,
}

const HORIZONTAL: [(&str, Horizontal); 3] =
    [("left", Horizontal::Left), ("center", Horizontal::Center), ("right", Horizontal::Right)];

const PANEL_POSITIONS: [(&str, PanelPosition); 3] =
    [("left", PanelPosition::Left), ("right", PanelPosition::Right), ("top", PanelPosition::Top)];

/// Texto livre (não vazio no padrão); o valor vazio é aceito e vira o texto vazio.
fn text_value(r: &Reader, section: &str, key: &str, fallback: &str) -> String {
    r.conf.get(section, key).unwrap_or(fallback).to_string()
}

/// Formato de data/hora do strftime; inválido = aviso e o padrão.
fn strftime(r: &mut Reader, section: &str, key: &str, fallback: &str) -> String {
    r.conf
        .parse_with(section, key, r.diag, |v| time::validate(v).map(|()| v.to_string()))
        .unwrap_or_else(|| fallback.to_string())
}

/// Formato do horário: vazio = sem horário; formato inválido = aviso e o padrão.
fn time_format(r: &mut Reader, section: &str, key: &str) -> Option<String> {
    r.conf
        .parse_with(section, key, r.diag, |v| {
            if v.trim().is_empty() {
                return Ok(None);
            }
            time::validate(v).map(|()| Some(v.to_string()))
        })
        .unwrap_or_else(|| Some(DEFAULT_TIME_FORMAT.to_string()))
}

/// Fonte de um texto: a família de `key` (vazia = `base`, a do programa), com o peso `weight`.
fn text_font(r: &mut Reader, section: &str, key: &str, base: Font, weight: u16) -> Font {
    let family = match r.string(section, key) {
        Some(name) => iced_ext::font(Some(&name)),
        None => base,
    };
    Font { weight: iced_ext::weight(weight), ..family }
}

/// A mesma fonte com outro peso.
fn with_weight(font: Font, weight: u16) -> Font {
    Font { weight: iced_ext::weight(weight), ..font }
}

impl Style {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let fg = Color::WHITE;
        let font = iced_ext::font(r.string("window", "font").as_deref());

        let header_weight = r.font_weight("header", "font-weight", 600);
        let header = HeaderStyle {
            show: r.boolean("header", "show", true),
            show_buttons: r.boolean("header", "show-buttons", true),
            align: r.choice("header", "align", &HORIZONTAL, Horizontal::Center),
            month_format: strftime(&mut r, "header", "month-format", "%B %Y"),
            prev_text: text_value(&r, "header", "prev-text", "‹"),
            next_text: text_value(&r, "header", "next-text", "›"),
            nav_padding: r.sides("header", "nav-padding", Sides { top: 2.0, right: 10.0, bottom: 2.0, left: 10.0 }),
            title_padding: r.sides("header", "title-padding", Sides { top: 4.0, right: 8.0, bottom: 4.0, left: 8.0 }),
            text: TextStyle {
                font: text_font(&mut r, "header", "font", font, header_weight),
                size: r.length("header", "font-size", 15.0),
                color: r.color_opt("header", "header-foreground").map(Color::from).unwrap_or(fg),
            },
            hover_background: r.color_opt("header", "hover-background").map(Color::from).unwrap_or(fg),
            radius: r.length("header", "radius", 8.0),
        };

        let weekdays_weight = r.font_weight("weekdays", "font-weight", 400);
        let weekdays = WeekdaysStyle {
            show: r.boolean("weekdays", "show", true),
            format: strftime(&mut r, "weekdays", "format", "%a"),
            text: TextStyle {
                font: text_font(&mut r, "weekdays", "font", font, weekdays_weight),
                size: r.length("weekdays", "font-size", 11.0),
                color: r.color_opt("weekdays", "muted").map(Color::from).unwrap_or(fg),
            },
        };

        let days_weight = r.font_weight("days", "font-weight", 400);
        let days_font = text_font(&mut r, "days", "font", font, days_weight);
        let days = DaysStyle {
            cell_width: r.length("days", "width", 48.0),
            cell_height: r.length("days", "height", 30.0),
            spacing: r.length("days", "spacing", 0.0),
            font: days_font,
            size: r.length("days", "font-size", 13.0),
            foreground: r.color_opt("days", "foreground").map(Color::from).unwrap_or(fg),
            muted: r.color_opt("days", "muted").map(Color::from).unwrap_or(fg),
            weekend: r.color_opt("days", "weekend-foreground").map(Color::from).unwrap_or(fg),
            weekend_background: r.color_opt("days", "weekend-background").map(Color::from),
            hover_background: r.color_opt("days", "hover-background").map(Color::from).unwrap_or(fg),
            radius: r.length("days", "radius", 8.0),
            show_other_months: r.boolean("days", "show-other-months", true),
        };

        let today_weight = r.font_weight("today", "today-font-weight", 400);
        let today = TodayStyle {
            foreground: r.color_opt("today", "today-foreground").map(Color::from).unwrap_or(Color::BLACK),
            background: r.color_opt("today", "today-background").map(Color::from).unwrap_or(fg),
            font: with_weight(days.font, today_weight),
            radius: r.length_opt("today", "today-radius").unwrap_or(days.radius),
            border: r.color_opt("today", "border").map(Color::from).unwrap_or(Color::TRANSPARENT),
            border_width: r.length("today", "border-width", 1.0),
            ring_width: r.length("today", "hover-ring-width", 2.0),
        };

        let week_weight = r.font_weight("week-numbers", "font-weight", 400);
        let week = WeekStyle {
            width: r.length("week-numbers", "width", 28.0),
            text: TextStyle {
                font: text_font(&mut r, "week-numbers", "font", font, week_weight),
                size: r.length("week-numbers", "font-size", 11.0),
                color: r.color_opt("week-numbers", "muted").map(Color::from).unwrap_or(fg),
            },
        };

        let today_panel = if r.boolean("today-panel", "show", true) {
            let weight = r.font_weight("today-panel", "font-weight", 400);
            let day_weight = r.font_weight("today-panel", "day-font-weight", 700);
            let time_weight = r.font_weight("today-panel", "time-font-weight", 600);
            Some(TodayPanelStyle {
                position: r.choice("today-panel", "position", &PANEL_POSITIONS, PanelPosition::Left),
                width: r.length("today-panel", "width", 140.0),
                spacing: r.length("today-panel", "spacing", 28.0),
                background: r.color_opt("today-panel", "background").map(Color::from).unwrap_or(Color::TRANSPARENT),
                radius: r.corners("today-panel", "radius", Corners::default()),
                padding: r.sides("today-panel", "padding", Sides::default()),
                divider: r.color_opt("today-panel", "divider").map(Color::from).unwrap_or(fg),
                divider_width: r.length("today-panel", "divider-width", 1.0),
                show_day: r.boolean("today-panel", "show-day", true),
                show_weekday: r.boolean("today-panel", "show-weekday", true),
                show_month: r.boolean("today-panel", "show-month", true),
                day: TextStyle {
                    font: text_font(&mut r, "today-panel", "day-font", font, day_weight),
                    size: r.length("today-panel", "day-font-size", 44.0),
                    color: r.color_opt("today-panel", "day-foreground").map(Color::from).unwrap_or(fg),
                },
                weekday_format: strftime(&mut r, "today-panel", "weekday-format", "%A"),
                weekday: TextStyle {
                    font: text_font(&mut r, "today-panel", "font", font, weight),
                    size: r.length("today-panel", "font-size", 14.0),
                    color: r.color_opt("today-panel", "foreground").map(Color::from).unwrap_or(fg),
                },
                month_format: strftime(&mut r, "today-panel", "month-format", "%B %Y"),
                month: TextStyle {
                    font: text_font(&mut r, "today-panel", "font", font, weight),
                    size: r.length("today-panel", "font-size", 14.0),
                    color: r.color_opt("today-panel", "muted").map(Color::from).unwrap_or(fg),
                },
                time_format: time_format(&mut r, "today-panel", "time-format"),
                time: TextStyle {
                    font: text_font(&mut r, "today-panel", "time-font", font, time_weight),
                    size: r.length("today-panel", "time-font-size", 28.0),
                    color: r.color_opt("today-panel", "time-foreground").map(Color::from).unwrap_or(fg),
                },
                time_gap: r.length("today-panel", "time-gap", 14.0),
            })
        } else {
            None
        };

        let footer_weight = r.font_weight("footer", "font-weight", 400);
        let footer = FooterStyle {
            show: r.boolean("footer", "show", true),
            today_padding: r.sides("footer", "today-padding", Sides { top: 2.0, right: 8.0, bottom: 2.0, left: 8.0 }),
            today_text: text_value(&r, "footer", "today-text", "Hoje"),
            hint: text_value(&r, "footer", "hint-text", "←→ mês · ↑↓ ano · Esc fecha"),
            text: TextStyle {
                font: text_font(&mut r, "footer", "font", font, footer_weight),
                size: r.length("footer", "font-size", 11.0),
                color: r.color_opt("footer", "muted").map(Color::from).unwrap_or(fg),
            },
        };

        Self {
            font,
            background: r.color_opt("window", "background").map(Color::from).unwrap_or(Color::BLACK),
            veil: r.color_opt("window", "veil").map(Color::from).unwrap_or(Color::TRANSPARENT),
            border: r.color_opt("window", "border").map(Color::from).unwrap_or(fg),
            border_width: r.length("window", "border-width", 1.0),
            radius: r.corners("window", "radius", Corners { top_left: 12.0, top_right: 12.0, bottom_right: 12.0, bottom_left: 12.0 }),
            padding: r.sides("window", "padding", Sides { top: 16.0, right: 16.0, bottom: 16.0, left: 16.0 }),
            shadow: r.shadow("window").map(Shadow::from),
            spacing: r.length("window", "spacing", 8.0),
            header,
            weekdays,
            days,
            today,
            week,
            today_panel,
            footer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_style_is_clean_and_matches_old_values() {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(rime_core::colors::DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let s = Style::from_conf(&conf, &palette, &mut d);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.radius, Corners { top_left: 12.0, top_right: 12.0, bottom_right: 12.0, bottom_left: 12.0 });
        assert_eq!(s.padding, Sides { top: 16.0, right: 16.0, bottom: 16.0, left: 16.0 });
        assert!(s.shadow.is_none());
        assert_eq!(s.veil, Color::TRANSPARENT);
        assert_eq!(s.header.month_format, "%B %Y");
        assert_eq!(s.header.prev_text, "‹");
        assert_eq!(s.weekdays.format, "%a");
        assert_eq!(s.days.spacing, 0.0);
        assert!(s.days.weekend_background.is_none());
        assert_eq!(s.today.radius, 8.0);
        assert_eq!(s.today.ring_width, 2.0);
        assert_eq!(s.footer.today_text, "Hoje");
        let p = s.today_panel.expect("painel");
        assert_eq!(p.position, PanelPosition::Left);
        assert_eq!(p.divider_width, 1.0);
        assert_eq!(p.time_gap, 14.0);
        assert_eq!(p.time_format.as_deref(), Some("%H:%M"));
    }

    #[test]
    fn new_keys_are_read() {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(rime_core::colors::DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let user = "[window]\nradius = 4 20\nshadow = surface\nshadow-blur = 9\n[days]\nspacing = 3\nshow-other-months = false\n[today-panel]\nposition = top\ndivider-width = 0\n[header]\nalign = right\n[footer]\ntoday-padding = 1 3\n";
        conf.merge(Conf::parse(user, "user", &mut d));
        let s = Style::from_conf(&conf, &palette, &mut d);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.radius.top_left, 4.0);
        assert_eq!(s.radius.top_right, 4.0);
        assert_eq!(s.radius.bottom_left, 20.0);
        assert!(s.shadow.is_some());
        assert_eq!(s.days.spacing, 3.0);
        assert!(!s.days.show_other_months);
        assert_eq!(s.header.align, Horizontal::Right);
        let p = s.today_panel.unwrap();
        assert_eq!(p.position, PanelPosition::Top);
        assert_eq!(p.divider_width, 0.0);
        assert_eq!(s.footer.today_padding.top, 1.0);
        assert_eq!(s.footer.today_padding.right, 3.0);
    }
}
