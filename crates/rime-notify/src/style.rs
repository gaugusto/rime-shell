//! Opções e aparência do rime-notify, a partir do `.conf` e da paleta compartilhada.

use std::time::Duration;

use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

use crate::notification::Urgency;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Position {
    pub fn is_top(self) -> bool {
        matches!(self, Position::TopLeft | Position::Top | Position::TopRight)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    Overlay,
    Top,
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub color: Color,
    pub size: f32,
    pub font: Font,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub position: Position,
    pub layer: LayerKind,
    pub margin: f32,
    pub gap: f32,
    pub width: f32,
    pub max_visible: usize,
    pub newest_on_top: bool,
    pub timeout: Duration,
    pub timeout_low: Duration,
    pub timeout_critical: Duration,
    pub pause_on_hover: bool,
    pub dnd_critical: bool,
    pub show_app_name: bool,
    pub max_summary_lines: usize,
    pub max_body_lines: usize,
    pub icons: bool,
    pub icon_size: f32,
    // Aparência
    pub background: Color,
    pub border: Color,
    pub border_low: Color,
    pub border_critical: Color,
    pub background_low: Color,
    pub background_critical: Color,
    pub border_width: f32,
    pub radius: f32,
    pub padding: f32,
    pub spacing: f32,
    pub app_name: TextStyle,
    pub summary: TextStyle,
    pub body: TextStyle,
    pub action: TextStyle,
    pub action_background: Color,
    pub action_hover: Color,
    pub action_radius: f32,
    pub center: Center,
}

/// Central de notificações.
#[derive(Debug, Clone)]
pub struct Center {
    pub history: usize,
    pub width: f32,
    pub margin: f32,
    pub padding: f32,
    pub gap: f32,
    pub background: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: f32,
    pub dnd_background: Color,
    pub dnd_foreground: Color,
    pub title: TextStyle,
    pub time: TextStyle,
}

impl Settings {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let g = "general";
        let base = iced_ext::font(conf.get(g, "font"));
        let fg: Color = rime_core::Color::WHITE.into();

        let text = |r: &mut Reader, section: &str, size: f32, weight: u16| TextStyle {
            color: r.color(section, "color", rime_core::Color::WHITE).into(),
            size: r.length(section, "font-size", size).max(6.0),
            font: Font { weight: iced_ext::weight(r.font_weight(section, "font-weight", weight)), ..base },
        };

        let background: Color = r.color("popup", "background", rime_core::Color::BLACK).into();
        let border: Color = r.color("popup", "border", rime_core::Color::WHITE).into();
        let app_name = text(&mut r, "app-name", 11.0, 400);
        let summary = text(&mut r, "summary", 15.0, 600);
        let body = text(&mut r, "body", 13.0, 400);
        let c = "center";
        let center = Center {
            history: r.integer(c, "history", 1..=1000, 100) as usize,
            width: r.length(c, "width", 420.0).max(200.0),
            margin: r.length(c, "margin", 12.0),
            padding: r.length(c, "padding", 12.0),
            gap: r.length(c, "gap", 8.0),
            background: r.color(c, "background", rime_core::Color::BLACK).into(),
            border: r.color(c, "border", rime_core::Color::WHITE).into(),
            border_width: r.length(c, "border-width", 1.0),
            radius: r.length(c, "radius", 12.0),
            dnd_background: r.color(c, "dnd-background", rime_core::Color::WHITE).into(),
            dnd_foreground: r.color(c, "dnd-foreground", rime_core::Color::BLACK).into(),
            title: text(&mut r, "center.title", 16.0, 600),
            time: text(&mut r, "center.time", 11.0, 400),
        };

        Self {
            position: r.choice(
                g,
                "position",
                &[
                    ("top-left", Position::TopLeft),
                    ("top", Position::Top),
                    ("top-right", Position::TopRight),
                    ("bottom-left", Position::BottomLeft),
                    ("bottom", Position::Bottom),
                    ("bottom-right", Position::BottomRight),
                ],
                Position::TopRight,
            ),
            layer: r.choice(g, "layer", &[("overlay", LayerKind::Overlay), ("top", LayerKind::Top)], LayerKind::Overlay),
            margin: r.length(g, "margin", 12.0),
            gap: r.length(g, "gap", 8.0),
            width: r.length(g, "width", 380.0).max(150.0),
            max_visible: r.integer(g, "max-visible", 1..=20, 5) as usize,
            newest_on_top: r.boolean(g, "newest-on-top", true),
            timeout: r.duration(g, "timeout", Duration::from_secs(5)),
            timeout_low: r.duration(g, "timeout-low", Duration::from_secs(3)),
            timeout_critical: r.duration(g, "timeout-critical", Duration::ZERO),
            pause_on_hover: r.boolean(g, "pause-on-hover", true),
            dnd_critical: r.boolean(g, "dnd-critical", true),
            show_app_name: r.boolean(g, "show-app-name", true),
            max_summary_lines: r.integer(g, "max-summary-lines", 1..=10, 2) as usize,
            max_body_lines: r.integer(g, "max-body-lines", 0..=30, 4) as usize,
            icons: r.boolean("icon", "enabled", true),
            icon_size: r.length("icon", "size", 48.0).max(8.0),
            background,
            border,
            border_low: r.color_opt("popup.low", "border").map(Into::into).unwrap_or(border),
            border_critical: r.color_opt("popup.critical", "border").map(Into::into).unwrap_or(border),
            background_low: r.color_opt("popup.low", "background").map(Into::into).unwrap_or(background),
            background_critical: r.color_opt("popup.critical", "background").map(Into::into).unwrap_or(background),
            border_width: r.length("popup", "border-width", 1.0),
            radius: r.length("popup", "radius", 10.0),
            padding: r.length("popup", "padding", 12.0),
            spacing: r.length("popup", "spacing", 12.0),
            app_name,
            summary,
            body,
            action: TextStyle {
                color: r.color_opt("action", "foreground").map(Into::into).unwrap_or(fg),
                size: r.length("action", "font-size", 13.0).max(6.0),
                font: base,
            },
            action_background: r.color("action", "background", rime_core::Color::BLACK).into(),
            action_hover: r.color("action", "hover-background", rime_core::Color::BLACK).into(),
            action_radius: r.length("action", "radius", 6.0),
            center,
        }
    }

    pub fn timeout_for(&self, urgency: Urgency) -> Duration {
        match urgency {
            Urgency::Low => self.timeout_low,
            Urgency::Normal => self.timeout,
            Urgency::Critical => self.timeout_critical,
        }
    }

    pub fn colors_for(&self, urgency: Urgency) -> (Color, Color) {
        match urgency {
            Urgency::Low => (self.background_low, self.border_low),
            Urgency::Normal => (self.background, self.border),
            Urgency::Critical => (self.background_critical, self.border_critical),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str) -> (Settings, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let palette = Palette::from_conf(&Conf::parse(DEFAULT_COLORS, "colors", &mut d), &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let u = Conf::parse(user, "user", &mut d);
        u.warn_unknown_against(&conf, &mut d);
        conf.merge(u);
        (Settings::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn defaults_are_clean() {
        let (s, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.position, Position::TopRight);
        assert_eq!(s.timeout_for(Urgency::Critical), Duration::ZERO);
        assert_eq!(s.border_critical, Color::from_rgb8(0xf7, 0x76, 0x8e));
        assert_eq!(s.summary.font.weight, iced::font::Weight::Semibold);
        assert_eq!(s.center.history, 100);
        assert_eq!(s.center.title.font.weight, iced::font::Weight::Semibold);
    }

    #[test]
    fn user_values() {
        let (s, d) = build("[general]\nposition = bottom\ntimeout = 10s\nmax-visible = 99\n");
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert_eq!(s.position, Position::Bottom);
        assert_eq!(s.timeout, Duration::from_secs(10));
        assert_eq!(s.max_visible, 5);
    }
}
