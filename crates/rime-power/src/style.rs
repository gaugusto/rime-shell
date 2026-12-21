//! Aparência do rime-power, montada a partir do `.conf` e da paleta compartilhada.

use std::path::PathBuf;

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

/// Fundo da tela inteira: a imagem do monitor (desfocada), escurecida pela cor de `color`.
#[derive(Debug, Clone)]
pub struct Background {
    /// Cor do escurecimento sobre a imagem, ou sobre a área de trabalho se não houver imagem.
    /// Já inclui a opacidade (`dim`).
    pub scrim: Color,
    /// Desfoque da imagem, em pixels da tela (0 desliga).
    pub blur: f32,
    /// Usa a imagem que o rime-bg está mostrando no monitor do menu.
    pub rime_bg: bool,
    /// Imagem de `[background] image`, já conferida (existe).
    pub image: Option<PathBuf>,
}

impl Background {
    /// Imagem de fundo para o monitor `output` (o do menu). Com `rime-bg`, a imagem que o
    /// rime-bg mostra nesse monitor; sem `output`, a do primeiro monitor. Sem ela (ou com
    /// `rime-bg` desligado), `image`.
    /// `current` é o que o rime-bg grava (`rime_core::wallpaper::read_current`).
    pub fn image_for(&self, output: Option<&str>, current: &[(String, PathBuf)]) -> Option<PathBuf> {
        if self.rime_bg {
            let found = match output {
                Some(name) => current.iter().find(|(n, _)| n == name).map(|(_, p)| p.clone()),
                None => current.first().map(|(_, p)| p.clone()),
            };
            if let Some(path) = found.filter(|p| p.is_file()) {
                return Some(path);
            }
        }
        self.image.clone()
    }
}

#[derive(Debug, Clone)]
pub struct Style {
    pub font_family: Option<String>,
    pub background: Background,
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

        // `dim` vale para a cor do escurecimento; a cor é uma entrada da paleta (sem alfa próprio).
        let background = {
            let color = r.color("background", "color", Color::BLACK);
            let dim = r
                .conf
                .parse_with("background", "dim", r.diag, |v| {
                    let n: f32 = v.trim().parse().map_err(|_| "número inválido".to_string())?;
                    if (0.0..=1.0).contains(&n) { Ok(n) } else { Err("use de 0 a 1".to_string()) }
                })
                .unwrap_or(0.6);
            let blur = r
                .conf
                .parse_with("background", "blur", r.diag, |v| {
                    let n: f32 = v.trim().parse().map_err(|_| "número inválido".to_string())?;
                    if (0.0..=200.0).contains(&n) { Ok(n) } else { Err("use de 0 a 200".to_string()) }
                })
                .unwrap_or(20.0);
            let rime_bg = r.conf.parse_with("background", "rime-bg", r.diag, value::boolean).unwrap_or(true);
            let image = r.conf.get("background", "image").map(str::trim).filter(|p| !p.is_empty()).and_then(|p| {
                let path = rime_core::paths::expand_home(p);
                if path.is_file() {
                    Some(path)
                } else {
                    let origin = r.conf.entry("background", "image").map(|e| e.origin.to_string()).unwrap_or_default();
                    r.diag.warn(format!("{origin}: [background] image = {p}: arquivo não encontrado; usando só a cor"));
                    None
                }
            });
            Background { scrim: Color { a: color.a * dim, ..color }, blur, rime_bg, image }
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
            background,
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

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str) -> (Style, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse(user, "user", &mut d));
        (Style::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn padrao_do_conf_embutido() {
        let (s, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.background.blur, 20.0);
        assert!(s.background.rime_bg);
        assert!(s.background.image.is_none());
        // Sem imagem, a cor de escurecimento é a antiga camada (fundo com opacidade 0.6).
        assert!((s.background.scrim.a - 0.6).abs() < 1e-6, "{}", s.background.scrim.a);
    }

    #[test]
    fn valores_invalidos_avisam() {
        let (s, d) = build("[background]\ndim = 3\nblur = -1\nimage = /nao/existe.png\n");
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
        assert_eq!(s.background.blur, 20.0);
        assert!(s.background.image.is_none());
    }

    #[test]
    fn imagem_do_monitor_do_menu() {
        let (s, _) = build("");
        let current = vec![
            ("DP-1".to_string(), PathBuf::from("/nao/existe/um.png")),
            ("DP-2".to_string(), PathBuf::from("/nao/existe/dois.png")),
        ];
        // Sem arquivo no disco, nenhuma imagem do rime-bg é usada.
        assert_eq!(s.background.image_for(Some("DP-2"), &current), None);
        let (mut s, _) = build("");
        s.background.image = Some(PathBuf::from("/caminho/da/config.png"));
        assert_eq!(s.background.image_for(Some("DP-2"), &current), Some(PathBuf::from("/caminho/da/config.png")));
        s.background.rime_bg = false;
        assert_eq!(s.background.image_for(None, &current), Some(PathBuf::from("/caminho/da/config.png")));
    }
}
