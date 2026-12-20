//! Paleta de cores única do rime-shell (`~/.config/rime-shell/colors.conf`).
//!
//! Os programas não aceitam cores literais nos seus `.conf`: só nomes desta paleta.
//! Assim, trocar o tema de todo o conjunto é editar um único arquivo.

use std::collections::HashMap;

use crate::conf::{Conf, Diagnostics};
use crate::paths;

pub const DEFAULT_COLORS: &str = include_str!("../../../config/colors.conf");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    pub fn from_rgba8(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Lê uma cor literal: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `transparent`.
    pub fn parse(value: &str) -> Result<Color, String> {
        let v = value.trim().to_ascii_lowercase();
        if v == "transparent" || v == "none" {
            return Ok(Color::TRANSPARENT);
        }
        if let Some(hex) = v.strip_prefix('#') {
            let hex: String = match hex.len() {
                3 | 4 => hex.chars().flat_map(|c| [c, c]).collect(),
                6 | 8 => hex.to_string(),
                _ => return Err("cor hexadecimal inválida".into()),
            };
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "cor hexadecimal inválida".to_string());
            let a = if hex.len() == 8 { byte(6)? as f32 / 255.0 } else { 1.0 };
            return Ok(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, a));
        }
        if let Some(args) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")) {
            let args = args.strip_suffix(')').ok_or("faltou ')'")?;
            let parts: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
            if !(3..=4).contains(&parts.len()) {
                return Err("rgb() precisa de 3 ou 4 valores".into());
            }
            let num = |s: &str| s.trim_end_matches('%').parse::<f32>().map_err(|_| format!("número inválido: {s}"));
            let channel = |s: &str| -> Result<u8, String> {
                let n = num(s)?;
                let n = if s.ends_with('%') { n * 2.55 } else { n };
                Ok(n.clamp(0.0, 255.0).round() as u8)
            };
            let alpha = match parts.get(3) {
                Some(s) if s.ends_with('%') => num(s)? / 100.0,
                Some(s) => num(s)?,
                None => 1.0,
            };
            return Ok(Color::from_rgba8(channel(parts[0])?, channel(parts[1])?, channel(parts[2])?, alpha.clamp(0.0, 1.0)));
        }
        Err("cor inválida (use #rrggbb, rgb(), rgba() ou transparent)".into())
    }
}

#[cfg(feature = "iced")]
impl From<Color> for iced::Color {
    fn from(c: Color) -> Self {
        iced::Color { r: c.r, g: c.g, b: c.b, a: c.a }
    }
}

/// Cores com nome. Nomes não definidos caem no padrão embutido.
#[derive(Debug, Clone)]
pub struct Palette {
    colors: HashMap<String, Color>,
}

impl Palette {
    /// Paleta embutida + `~/.config/rime-shell/colors.conf` (criado se não existir).
    pub fn load(diag: &mut Diagnostics) -> Self {
        let conf = Conf::load_layered(DEFAULT_COLORS, paths::colors_conf().as_deref(), true, diag);
        Self::from_conf(&conf, diag)
    }

    pub fn from_conf(conf: &Conf, diag: &mut Diagnostics) -> Self {
        let mut colors = HashMap::new();
        let Some(section) = conf.section("colors") else {
            diag.warn("colors.conf: falta a seção [colors]");
            return Self { colors };
        };
        for other in conf.sections().iter().filter(|s| s.name != "colors") {
            if let Some(e) = other.entries.first() {
                diag.warn(format!("{}: seção desconhecida em colors.conf: [{}]", e.origin, other.name));
            }
        }
        // Resolve referências entre nomes (border-focus = accent), com limite contra ciclos.
        let raw: HashMap<&str, &crate::conf::Entry> = section.entries.iter().map(|e| (e.key.as_str(), e)).collect();
        for (name, entry) in &raw {
            let mut value = entry.value.as_str();
            let mut hops = 0;
            while let Some(next) = raw.get(value.trim().to_ascii_lowercase().as_str()) {
                hops += 1;
                if hops > 16 {
                    break;
                }
                value = next.value.as_str();
            }
            if hops > 16 {
                diag.warn(format!("{}: referência circular na cor {name}", entry.origin));
                continue;
            }
            match Color::parse(value) {
                Ok(c) => {
                    colors.insert(name.to_string(), c);
                }
                Err(e) => {
                    diag.warn(format!("{}: cor {name} = {}: {e}", entry.origin, entry.value));
                    // Cor inválida do usuário: vale a da camada anterior (o padrão), se literal.
                    let mut prev = entry.previous.as_deref();
                    while let Some(p) = prev {
                        if let Ok(c) = Color::parse(&p.value) {
                            colors.insert(name.to_string(), c);
                            break;
                        }
                        prev = p.previous.as_deref();
                    }
                }
            }
        }
        Self { colors }
    }

    pub fn get(&self, name: &str) -> Option<Color> {
        self.colors.get(&name.trim().to_ascii_lowercase()).copied()
    }

    /// Nome de cor vindo do `.conf` de um programa. Só aceita nomes da paleta (ou
    /// `transparent`), para as cores continuarem num único arquivo.
    pub fn resolve(&self, name: &str) -> Result<Color, String> {
        let n = name.trim().to_ascii_lowercase();
        if n == "transparent" || n == "none" {
            return Ok(Color::TRANSPARENT);
        }
        if n.starts_with('#') || n.starts_with("rgb") {
            return Err("use o nome de uma cor de ~/.config/rime-shell/colors.conf, não um valor literal".into());
        }
        self.get(&n).ok_or_else(|| format!("cor não definida em colors.conf: {n}"))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.colors.keys().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(user: &str) -> (Palette, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(DEFAULT_COLORS, "padrão", &mut d);
        conf.merge(Conf::parse(user, "user", &mut d));
        (Palette::from_conf(&conf, &mut d), d)
    }

    #[test]
    fn default_palette_is_clean() {
        let (p, d) = palette("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(p.get("background"), Some(Color::from_rgba8(0x1a, 0x1b, 0x26, 1.0)));
        // border-focus aponta para accent.
        assert_eq!(p.get("border-focus"), p.get("accent"));
        assert_eq!(p.get("overlay").unwrap().a, 0xe6 as f32 / 255.0);
    }

    #[test]
    fn user_overrides_and_extends() {
        let (p, d) = palette("[colors]\naccent = #ff0000\npurple = rgb(157 124 216)\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(p.get("accent"), Some(Color::from_rgba8(255, 0, 0, 1.0)));
        assert_eq!(p.get("border-focus"), Some(Color::from_rgba8(255, 0, 0, 1.0)));
        assert!(p.get("purple").is_some());
    }

    #[test]
    fn resolve_rejects_literals() {
        let (p, _) = palette("");
        assert!(p.resolve("accent").is_ok());
        assert!(p.resolve("#ffffff").is_err());
        assert!(p.resolve("inexistente").is_err());
        assert_eq!(p.resolve("transparent").unwrap(), Color::TRANSPARENT);
    }

    #[test]
    fn invalid_user_color_keeps_default() {
        let (p, d) = palette("[colors]\nbackground = #zzzzzz\n");
        assert_eq!(d.messages().len(), 1);
        assert_eq!(p.get("background"), Some(Color::from_rgba8(0x1a, 0x1b, 0x26, 1.0)));
    }

    #[test]
    fn cycles_and_bad_values() {
        let (_, d) = palette("[colors]\na = b\nb = a\nruim = #12\n");
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
    }
}
