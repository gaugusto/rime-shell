//! Opções e aparência do rime-osd, a partir do `.conf` e da paleta compartilhada.

use std::time::Duration;

use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

/// Onde o OSD aparece na vertical (sempre centralizado na horizontal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Center,
    Bottom,
}

/// Quais monitores recebem o brilho.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Outputs {
    /// Todos os monitores com DDC/CI que foram casados com uma saída conectada.
    All,
    /// Nenhum: o brilho é só simulado (útil para testar o OSD sem mexer no monitor).
    None,
    /// Só estas saídas (ex.: `DP-1`, `DP-2`).
    List(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub timeout: Duration,
    pub position: Position,
    pub margin: f32,
    /// Saída onde o OSD aparece; `None` = a que tem o foco no niri.
    pub monitor: Option<String>,
    pub window: Window,
    pub bar: Bar,
    pub volume: Volume,
    pub brightness: Brightness,
}

#[derive(Debug, Clone)]
pub struct Window {
    pub width: f32,
    pub padding: f32,
    pub radius: f32,
    pub border_width: f32,
    pub background: Color,
    pub border: Color,
    pub foreground: Color,
    pub font: Font,
    pub font_size: f32,
    pub icon_size: f32,
    pub spacing: f32,
}

#[derive(Debug, Clone)]
pub struct Bar {
    pub height: f32,
    pub radius: f32,
    pub background: Color,
    pub fill: Color,
    /// Cor do preenchimento acima de 100% (volume amplificado).
    pub over: Color,
}

#[derive(Debug, Clone)]
pub struct Volume {
    pub show: bool,
    /// Cor do ícone, da barra e do texto quando o som está mudo.
    pub muted: Color,
}

#[derive(Debug, Clone)]
pub struct Brightness {
    pub show: bool,
    pub step: i32,
    pub outputs: Outputs,
}

impl Settings {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let g = "general";
        let monitor = r.string(g, "monitor").filter(|m| m != "focused");
        let w = "window";
        let font = iced_ext::font(conf.get(w, "font"));
        let window = Window {
            width: r.length(w, "width", 340.0).max(120.0),
            padding: r.length(w, "padding", 14.0),
            radius: r.length(w, "radius", 14.0),
            border_width: r.length(w, "border-width", 1.0),
            background: r.color(w, "background", rime_core::Color::BLACK).into(),
            border: r.color(w, "border", rime_core::Color::WHITE).into(),
            foreground: r.color(w, "foreground", rime_core::Color::WHITE).into(),
            font: Font { weight: iced_ext::weight(r.font_weight(w, "font-weight", 600)), ..font },
            font_size: r.length(w, "font-size", 15.0).max(6.0),
            icon_size: r.length(w, "icon-size", 26.0).max(8.0),
            spacing: r.length(w, "spacing", 12.0),
        };
        let b = "bar";
        let bar = Bar {
            height: r.length(b, "height", 10.0).max(2.0),
            radius: r.length(b, "radius", 5.0),
            background: r.color(b, "background", rime_core::Color::BLACK).into(),
            fill: r.color(b, "foreground", rime_core::Color::WHITE).into(),
            over: r.color(b, "over-foreground", rime_core::Color::WHITE).into(),
        };
        let v = "volume";
        let volume = Volume {
            show: r.boolean(v, "show", true),
            muted: r.color(v, "muted-foreground", rime_core::Color::WHITE).into(),
        };
        let br = "brightness";
        let outputs = r.conf.parse_with(br, "outputs", r.diag, parse_outputs).unwrap_or(Outputs::All);
        let brightness = Brightness {
            show: r.boolean(br, "show", true),
            step: r.integer(br, "step", 1..=50, 5) as i32,
            outputs,
        };
        Self {
            timeout: r.duration(g, "timeout", Duration::from_millis(1500)),
            position: r.choice(
                g,
                "position",
                &[("top", Position::Top), ("center", Position::Center), ("bottom", Position::Bottom)],
                Position::Bottom,
            ),
            margin: r.length(g, "margin", 96.0),
            monitor,
            window,
            bar,
            volume,
            brightness,
        }
    }
}

/// `all`, `none` ou uma lista de saídas separadas por vírgula (`DP-1, DP-2`).
pub fn parse_outputs(v: &str) -> Result<Outputs, String> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("all") {
        return Ok(Outputs::All);
    }
    if v.eq_ignore_ascii_case("none") {
        return Ok(Outputs::None);
    }
    let list: Vec<String> = v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    if list.is_empty() {
        return Err("use all, none ou uma lista de saídas (DP-1, DP-2)".into());
    }
    Ok(Outputs::List(list))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_accept_all_none_or_a_list() {
        assert_eq!(parse_outputs("all"), Ok(Outputs::All));
        assert_eq!(parse_outputs(" None "), Ok(Outputs::None));
        assert_eq!(parse_outputs("DP-1, DP-2"), Ok(Outputs::List(vec!["DP-1".into(), "DP-2".into()])));
        assert_eq!(parse_outputs("DP-1,"), Ok(Outputs::List(vec!["DP-1".into()])));
        assert!(parse_outputs(" , ").is_err());
    }
}
