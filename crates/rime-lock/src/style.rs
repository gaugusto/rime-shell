//! Configuração do rime-lock, montada a partir do `.conf` e da paleta compartilhada.

use std::path::PathBuf;

use chrono::Locale;
use chrono::format::{Item, StrftimeItems};
use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::{Conf, Diagnostics, Palette, iced_ext};

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub color: Color,
    pub size: f32,
    pub font: Font,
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
    pub key_highlight: Color,
    pub delete_highlight: Color,
    pub feedback: std::time::Duration,
    pub shake: std::time::Duration,
    pub shake_distance: f32,
    pub border_width: f32,
    pub radius: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct MessageStyle {
    pub size: f32,
    pub color: Color,
    pub error: Color,
    pub warning: Color,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub pam_service: String,
    pub locale: Locale,
    pub font: Font,
    pub show_clock: bool,
    pub show_date: bool,
    pub show_user: bool,
    pub show_caps_lock: bool,
    pub clock_format: String,
    pub date_format: String,
    pub spacing: f32,
    pub background: Color,
    /// Usa a imagem que o rime-bg está mostrando (ver [`rime_bg_image`]).
    pub rime_bg: bool,
    /// Imagem de `[background] image`, já conferida.
    pub image: Option<PathBuf>,
    pub dim: f32,
    /// Desfoque da imagem, em pixels da tela (0 desliga).
    pub blur: f32,
    pub clock: TextStyle,
    pub date: TextStyle,
    pub user: TextStyle,
    pub input: InputStyle,
    pub message: MessageStyle,
}

impl Settings {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let fg = Color::WHITE;
        let color = |r: &mut Reader, s: &str, k: &str, fallback: Color| -> Color {
            r.color_opt(s, k).map(Into::into).unwrap_or(fallback)
        };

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
            let path = expand_home(&p);
            if path.is_file() {
                Some(path)
            } else {
                let origin = r.conf.entry("background", "image").map(|e| e.origin.to_string()).unwrap_or_default();
                r.diag.warn(format!("{origin}: [background] image = {p}: arquivo não encontrado; usando só a cor"));
                None
            }
        });

        let text = |r: &mut Reader, section: &str, fallback_size: f32| -> TextStyle {
            let weight = r.font_weight(section, "font-weight", 400);
            TextStyle {
                color: color(r, section, "color", fg),
                size: r.length(section, "font-size", fallback_size).max(6.0),
                font: Font { weight: iced_ext::weight(weight), ..font },
            }
        };

        let border = color(&mut r, "input", "border", fg);
        let input = InputStyle {
            width: r.length("input", "width", 320.0).max(80.0),
            height: r.length("input", "height", 44.0).max(16.0),
            font_size: r.length("input", "font-size", 16.0).max(6.0),
            placeholder_text: r.conf.get("input", "placeholder-text").unwrap_or("").to_string(),
            background: color(&mut r, "input", "background", Color::BLACK),
            foreground: color(&mut r, "input", "foreground", fg),
            placeholder: color(&mut r, "input", "placeholder", fg),
            border,
            border_focus: color(&mut r, "input", "border-focus", border),
            border_checking: color(&mut r, "input", "border-checking", border),
            border_error: color(&mut r, "input", "border-error", border),
            key_highlight: color(&mut r, "input", "key-highlight", border),
            delete_highlight: color(&mut r, "input", "delete-highlight", border),
            feedback: r.duration("input", "feedback", std::time::Duration::from_millis(250)),
            shake: r.duration("input", "shake", std::time::Duration::from_millis(450)),
            shake_distance: r.length("input", "shake-distance", 12.0),
            border_width: r.length("input", "border-width", 2.0),
            radius: r.length("input", "radius", 0.0),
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
            background: color(&mut r, "background", "color", Color::BLACK),
            rime_bg: r.boolean("background", "rime-bg", true),
            image,
            dim: r.number("background", "dim", 0.0..=1.0, 0.4),
            blur: r.number("background", "blur", 0.0..=200.0, 0.0),
            clock: text(&mut r, "clock", 72.0),
            date: text(&mut r, "date", 18.0),
            user: text(&mut r, "user", 16.0),
            input,
            message: MessageStyle {
                size: r.length("message", "font-size", 14.0).max(6.0),
                color: color(&mut r, "message", "color", fg),
                error: color(&mut r, "message", "error", fg),
                warning: color(&mut r, "message", "warning", fg),
            },
        }
    }
}

/// Imagem que o rime-bg está mostrando: a do primeiro monitor (em ordem de nome) cujo
/// arquivo ainda existe.
pub fn rime_bg_image() -> Option<PathBuf> {
    rime_core::wallpaper::read_current().into_iter().map(|(_, path)| path).find(|p| p.is_file())
}

fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest)).unwrap_or_else(|| p.into()),
        None => p.into(),
    }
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
        assert_eq!(s.background, Color::from_rgb8(0x1a, 0x1b, 0x26));
        assert_eq!(s.input.border_error, Color::from_rgb8(0xf7, 0x76, 0x8e));
        assert_eq!(s.input.border_focus, Color::from_rgb8(0x7a, 0xa2, 0xf7));
        assert_eq!(s.clock.size, 72.0);
        assert_eq!(s.input.placeholder_text, "Senha");
        assert_eq!(s.input.key_highlight, Color::from_rgb8(0xbb, 0x9a, 0xf7));
        assert_eq!(s.input.feedback, std::time::Duration::from_millis(250));
        assert_eq!(s.input.shake, std::time::Duration::from_millis(450));
        assert_eq!(s.message.warning, Color::from_rgb8(0xe0, 0xaf, 0x68));
        assert!(s.show_caps_lock);
        assert_eq!(s.locale, Locale::pt_BR);
        assert!(s.image.is_none());
        assert!(s.rime_bg);
        assert_eq!(s.blur, 0.0);
    }

    #[test]
    fn blur_key_is_read() {
        let (s, d) = build("[general]\nlocale = pt_BR\n[background]\nblur = 12.5\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.blur, 12.5);
        for bad in ["-1", "500", "muito"] {
            let (s, d) = build(&format!("[general]\nlocale = pt_BR\n[background]\nblur = {bad}\n"));
            assert_eq!(d.messages().len(), 1, "{bad}: {:?}", d.messages());
            assert_eq!(s.blur, 0.0);
        }
    }

    #[test]
    fn rime_bg_key_is_read() {
        let (s, d) = build("[general]\nlocale = pt_BR\n[background]\nrime-bg = false\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert!(!s.rime_bg);
        let (_, d) = build("[general]\nlocale = pt_BR\n[background]\nrime-bg = talvez\n");
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
    }

    #[test]
    fn invalid_values_warn_and_keep_defaults() {
        let (s, d) = build(
            "[general]\nclock-format = %Q\n[background]\ndim = 3\nimage = /nao/existe.png\n[input]\nborder = #fff\n",
        );
        assert_eq!(d.messages().len(), 4, "{:?}", d.messages());
        assert_eq!(s.clock_format, "%H:%M");
        assert_eq!(s.dim, 0.4);
        assert!(s.image.is_none());
        assert_eq!(s.input.border, Color::from_rgb8(0x3d, 0x59, 0xa1));
    }
}
