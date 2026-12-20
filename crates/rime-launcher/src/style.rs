//! Aparência do rime-launcher, montada a partir do `.conf` e da paleta compartilhada.

use std::time::Duration;

use iced::font::Weight;
use iced::Color;
use rime_core::{value, Conf, Diagnostics, Palette};

/// Altura de linha padrão do texto no iced (1,3 × tamanho da fonte).
const LINE_HEIGHT: f32 = 1.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub color: Color,
    pub width: f32,
}

#[derive(Debug, Clone)]
pub struct WindowStyle {
    pub background: Color,
    pub border: Border,
    pub radius: f32,
    pub padding: f32,
    pub spacing: f32,
    pub width: f32,
    pub font_family: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct InputStyle {
    pub background: Color,
    pub color: Color,
    pub placeholder: Color,
    pub selection: Color,
    pub border: Border,
    pub focus_border: Option<Color>,
    pub radius: f32,
    pub padding: [f32; 2],
    pub font_size: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RowState {
    pub background: Option<Color>,
    pub color: Option<Color>,
    pub border: Option<Border>,
}

#[derive(Debug, Clone, Copy)]
pub struct RowStyle {
    pub normal: RowState,
    pub hover: RowState,
    pub selected: RowState,
    pub radius: f32,
    pub height: f32,
    pub dmenu_height: f32,
    pub padding: [f32; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub color: Option<Color>,
    pub selected_color: Option<Color>,
    pub font_size: f32,
    pub weight: Weight,
}

#[derive(Debug, Clone)]
pub struct Style {
    pub window: WindowStyle,
    pub input: InputStyle,
    pub row: RowStyle,
    pub title: TextStyle,
    pub subtitle: TextStyle,
    pub icon_size: f32,
    pub footer_color: Color,
    pub footer_size: f32,
    pub backdrop: Backdrop,
}

/// Escurecimento da tela atrás do painel.
#[derive(Debug, Clone, Copy)]
pub struct Backdrop {
    /// Cor já com a opacidade aplicada.
    pub color: Color,
    pub fade: Duration,
}

/// Leitor tipado sobre o `.conf`: valores inválidos geram aviso e usam o padrão.
struct Reader<'a> {
    conf: &'a Conf,
    palette: &'a Palette,
    diag: &'a mut Diagnostics,
}

impl Reader<'_> {
    fn color_opt(&mut self, section: &str, key: &str) -> Option<Color> {
        let palette = self.palette;
        self.conf.parse_with(section, key, self.diag, |v| palette.resolve(v)).map(Into::into)
    }

    fn color(&mut self, section: &str, key: &str, fallback: Color) -> Color {
        self.color_opt(section, key).unwrap_or(fallback)
    }

    fn length(&mut self, section: &str, key: &str, fallback: f32) -> f32 {
        self.conf.parse_with(section, key, self.diag, value::length).unwrap_or(fallback)
    }

    fn length_opt(&mut self, section: &str, key: &str) -> Option<f32> {
        self.conf.parse_with(section, key, self.diag, value::length)
    }

    fn padding(&mut self, section: &str, key: &str, fallback: [f32; 2]) -> [f32; 2] {
        self.conf.parse_with(section, key, self.diag, value::padding).unwrap_or(fallback)
    }

    fn weight(&mut self, section: &str, key: &str) -> Weight {
        self.conf.parse_with(section, key, self.diag, weight).unwrap_or(Weight::Normal)
    }

    /// Estado de linha: só o que estiver definido na seção (o resto herda de `[row]`).
    fn row_state(&mut self, section: &str) -> RowState {
        let color = self.color_opt(section, "border");
        let width = self.length_opt(section, "border-width");
        let border = match (color, width) {
            (None, None) => None,
            (c, w) => Some(Border { color: c.unwrap_or(Color::TRANSPARENT), width: w.unwrap_or(1.0) }),
        };
        RowState {
            background: self.color_opt(section, "background"),
            color: self.color_opt(section, "foreground"),
            border,
        }
    }
}

impl Style {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader { conf, palette, diag };
        let fg = Color::WHITE;

        let font = conf.get("window", "font").map(str::trim).filter(|f| !f.is_empty()).map(String::from);
        let window = WindowStyle {
            background: r.color("window", "background", Color::BLACK),
            border: Border {
                color: r.color("window", "border", fg),
                width: r.length("window", "border-width", 0.0),
            },
            radius: r.length("window", "radius", 0.0),
            padding: r.length("window", "padding", 12.0),
            spacing: r.length("window", "spacing", 8.0),
            width: r.length("window", "width", 640.0).max(200.0),
            font_family: font,
        };

        let input = InputStyle {
            background: r.color("input", "background", Color::BLACK),
            color: r.color("input", "foreground", fg),
            placeholder: r.color("input", "placeholder", fg),
            selection: r.color("input", "selection", fg),
            border: Border {
                color: r.color("input", "border", fg),
                width: r.length("input", "border-width", 1.0),
            },
            focus_border: r.color_opt("input", "border-focus"),
            radius: r.length("input", "radius", 0.0),
            padding: r.padding("input", "padding", [10.0, 12.0]),
            font_size: r.length("input", "font-size", 18.0).max(6.0),
        };

        let normal = r.row_state("row");
        let row = RowStyle {
            normal: RowState { color: normal.color.or(Some(fg)), ..normal },
            hover: r.row_state("row.hover"),
            selected: r.row_state("row.selected"),
            radius: r.length("row", "radius", 0.0),
            height: r.length("row", "height", 48.0).max(12.0),
            dmenu_height: r.length("row", "dmenu-height", 30.0).max(12.0),
            padding: r.padding("row", "padding", [0.0, 10.0]),
        };

        let title = TextStyle {
            color: r.color_opt("title", "color"),
            selected_color: r.color_opt("title.selected", "color"),
            font_size: r.length("title", "font-size", 16.0).max(6.0),
            weight: r.weight("title", "font-weight"),
        };
        let subtitle = TextStyle {
            color: r.color_opt("subtitle", "color"),
            selected_color: r.color_opt("subtitle.selected", "color"),
            font_size: r.length("subtitle", "font-size", 12.0).max(6.0),
            weight: r.weight("subtitle", "font-weight"),
        };

        Self {
            window,
            input,
            row,
            title,
            subtitle,
            icon_size: r.length("icon", "size", 32.0).max(8.0),
            footer_color: r.color("footer", "color", fg),
            footer_size: r.length("footer", "font-size", 12.0).max(6.0),
            backdrop: Backdrop {
                color: {
                    let c = r.color("backdrop", "color", Color::BLACK);
                    let opacity = r
                        .conf
                        .parse_with("backdrop", "opacity", r.diag, |v| {
                            let n: f32 = v.trim().parse().map_err(|_| "número inválido".to_string())?;
                            if (0.0..=1.0).contains(&n) { Ok(n) } else { Err("use de 0 a 1".to_string()) }
                        })
                        .unwrap_or(0.5);
                    Color { a: c.a * opacity, ..c }
                },
                fade: r.conf.parse_with("backdrop", "fade", r.diag, value::duration).unwrap_or(Duration::from_millis(120)),
            },
        }
    }

    pub fn row_height(&self, dmenu: bool) -> f32 {
        if dmenu { self.row.dmenu_height } else { self.row.height }
    }

    pub fn input_height(&self) -> f32 {
        self.input.font_size * LINE_HEIGHT + self.input.padding[0] * 2.0 + self.input.border.width * 2.0
    }

    pub fn footer_height(&self) -> f32 {
        self.footer_size * LINE_HEIGHT
    }
}

fn weight(value: &str) -> Result<Weight, String> {
    Ok(match value.trim().to_ascii_lowercase().as_str() {
        "thin" | "100" => Weight::Thin,
        "extralight" | "extra-light" | "200" => Weight::ExtraLight,
        "light" | "300" => Weight::Light,
        "normal" | "regular" | "400" => Weight::Normal,
        "medium" | "500" => Weight::Medium,
        "semibold" | "semi-bold" | "600" => Weight::Semibold,
        "bold" | "700" => Weight::Bold,
        "extrabold" | "extra-bold" | "800" => Weight::ExtraBold,
        "black" | "900" => Weight::Black,
        _ => return Err("peso de fonte inválido".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str, colors: &str) -> (Style, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        cconf.merge(Conf::parse(colors, "user-colors", &mut d));
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let user = Conf::parse(user, "user", &mut d);
        user.warn_unknown_against(&conf, &mut d);
        conf.merge(user);
        (Style::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn default_conf_is_clean() {
        let (s, d) = build("", "");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.window.background, Color::from_rgb8(0x24, 0x28, 0x3b));
        assert_eq!(s.title.selected_color, Some(Color::from_rgb8(0x7a, 0xa2, 0xf7)));
        assert_eq!(s.title.weight, Weight::Semibold);
        assert_eq!(s.row.selected.border.unwrap().width, 1.0);
        assert!(s.row.hover.border.is_none());
        assert_eq!(s.input.padding, [10.0, 12.0]);
    }

    #[test]
    fn colors_follow_shared_palette() {
        // Mudar a paleta compartilhada muda o launcher sem tocar no rime-launcher.conf.
        let (s, d) = build("", "[colors]\naccent = #ff0000\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.title.selected_color, Some(Color::from_rgb8(255, 0, 0)));
        assert_eq!(s.input.focus_border, Some(Color::from_rgb8(255, 0, 0)));
    }

    #[test]
    fn literal_colors_and_typos_warn() {
        let (s, d) = build("[window]\nbackground = #000000\nwidht = 700\n[row.selected]\nbackground = accent-alt\n", "");
        assert_eq!(d.messages().len(), 2, "{:?}", d.messages());
        // O valor literal foi recusado: continua o padrão.
        assert_eq!(s.window.background, Color::from_rgb8(0x24, 0x28, 0x3b));
        assert_eq!(s.row.selected.background, Some(Color::from_rgb8(0xbb, 0x9a, 0xf7)));
    }
}
