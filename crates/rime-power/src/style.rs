//! Aparência do rime-power, montada a partir do `.conf` e da paleta compartilhada.

use iced::font::Weight;
use iced::Color;
use rime_core::{value, Conf, Diagnostics, Palette};

/// Texto de uma linha (rodapé).
#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub size: f32,
    pub color: Color,
}

/// Cores de um botão em um estado.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
}

#[derive(Debug, Clone, Copy)]
pub struct ButtonStyle {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub border_width: f32,
    /// Espaço entre o ícone e o rótulo.
    pub spacing: f32,
    pub icon_size: f32,
    pub font_size: f32,
    pub font_weight: Weight,
    pub normal: Look,
    pub selected: Look,
    pub confirm: Look,
}

#[derive(Debug, Clone)]
pub struct Style {
    pub font_family: Option<String>,
    /// Camada escura por cima da tela inteira (cor da paleta, já com a opacidade).
    pub overlay: Color,
    /// Espaço entre os botões.
    pub row_spacing: f32,
    pub button: ButtonStyle,
    pub footer: TextStyle,
    /// Cor do aviso "pressione de novo para confirmar".
    pub footer_alert: Color,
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

    /// Cores de um botão: `<prefixo>-background`, `<prefixo>-foreground` e `<prefixo>-border`.
    fn look(&mut self, prefix: &str, fallback: Look) -> Look {
        let section = "button";
        Look {
            background: self.color(section, &format!("{prefix}-background"), fallback.background),
            foreground: self.color(section, &format!("{prefix}-foreground"), fallback.foreground),
            border: self.color(section, &format!("{prefix}-border"), fallback.border),
        }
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

        // A opacidade vale para a cor da camada; a cor é uma entrada da paleta (sem alfa próprio).
        let overlay = {
            let c = r.color("overlay", "color", Color::BLACK);
            let opacity = r
                .conf
                .parse_with("overlay", "opacity", r.diag, |v| {
                    let n: f32 = v.trim().parse().map_err(|_| "número inválido".to_string())?;
                    if (0.0..=1.0).contains(&n) { Ok(n) } else { Err("use de 0 a 1".to_string()) }
                })
                .unwrap_or(0.6);
            Color { a: c.a * opacity, ..c }
        };

        let normal = r.look("normal", Look { background: Color::BLACK, foreground: fg, border: fg });
        let selected = r.look("selected", normal);
        let confirm = r.look("confirm", normal);
        let button = ButtonStyle {
            width: r.length("button", "width", 180.0),
            height: r.length("button", "height", 180.0),
            radius: r.length("button", "radius", 16.0),
            border_width: r.length("button", "border-width", 2.0),
            spacing: r.length("button", "spacing", 14.0),
            icon_size: r.length("button", "icon-size", 64.0),
            font_size: r.length("button", "font-size", 16.0),
            font_weight: r.weight("button", "font-weight", Weight::Semibold),
            normal,
            selected,
            confirm,
        };

        Self {
            font_family,
            overlay,
            row_spacing: r.length("row", "spacing", 24.0),
            button,
            footer: TextStyle {
                size: r.length("footer", "font-size", 13.0),
                color: r.color("footer", "muted", fg),
            },
            footer_alert: r.color("footer", "alert", fg),
        }
    }
}
