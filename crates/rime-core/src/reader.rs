//! Leitura tipada do `.conf` de um programa, com a paleta compartilhada para as cores.
//!
//! Valor inválido: aviso em `Diagnostics` e o padrão embutido (ou o `fallback`) continua.

use std::time::Duration;

use crate::colors::{Color, Palette};
use crate::conf::{Conf, Diagnostics};
use crate::value;

pub struct Reader<'a> {
    pub conf: &'a Conf,
    pub palette: &'a Palette,
    pub diag: &'a mut Diagnostics,
}

impl<'a> Reader<'a> {
    pub fn new(conf: &'a Conf, palette: &'a Palette, diag: &'a mut Diagnostics) -> Self {
        Self { conf, palette, diag }
    }

    /// Cor da paleta; valor vazio (`chave = ""`) conta como não definido, sem aviso.
    pub fn color_opt(&mut self, section: &str, key: &str) -> Option<Color> {
        if self.conf.get(section, key).is_some_and(|v| v.trim().is_empty()) {
            return None;
        }
        let palette = self.palette;
        self.conf.parse_with(section, key, self.diag, |v| palette.resolve(v))
    }

    pub fn color(&mut self, section: &str, key: &str, fallback: Color) -> Color {
        self.color_opt(section, key).unwrap_or(fallback)
    }

    pub fn length_opt(&mut self, section: &str, key: &str) -> Option<f32> {
        self.conf.parse_with(section, key, self.diag, value::length)
    }

    pub fn length(&mut self, section: &str, key: &str, fallback: f32) -> f32 {
        self.length_opt(section, key).unwrap_or(fallback)
    }

    pub fn padding(&mut self, section: &str, key: &str, fallback: [f32; 2]) -> [f32; 2] {
        self.conf.parse_with(section, key, self.diag, value::padding).unwrap_or(fallback)
    }

    pub fn boolean(&mut self, section: &str, key: &str, fallback: bool) -> bool {
        self.conf.parse_with(section, key, self.diag, value::boolean).unwrap_or(fallback)
    }

    pub fn duration(&mut self, section: &str, key: &str, fallback: Duration) -> Duration {
        self.conf.parse_with(section, key, self.diag, value::duration).unwrap_or(fallback)
    }

    /// Inteiro dentro de `range` (inclusivo).
    pub fn integer(&mut self, section: &str, key: &str, range: std::ops::RangeInclusive<i64>, fallback: i64) -> i64 {
        self.conf
            .parse_with(section, key, self.diag, |v| {
                let n = value::integer(v)?;
                if range.contains(&n) {
                    Ok(n)
                } else {
                    Err(format!("use de {} a {}", range.start(), range.end()))
                }
            })
            .unwrap_or(fallback)
    }

    /// Número decimal dentro de `range` (inclusivo).
    pub fn number(&mut self, section: &str, key: &str, range: std::ops::RangeInclusive<f32>, fallback: f32) -> f32 {
        self.conf
            .parse_with(section, key, self.diag, |v| {
                let n: f32 = v.trim().parse().map_err(|_| "número inválido".to_string())?;
                if range.contains(&n) {
                    Ok(n)
                } else {
                    Err(format!("use de {} a {}", range.start(), range.end()))
                }
            })
            .unwrap_or(fallback)
    }

    /// Peso de fonte de 100 a 900 (aceita também nomes: normal, semibold, bold…).
    pub fn font_weight(&mut self, section: &str, key: &str, fallback: u16) -> u16 {
        self.conf.parse_with(section, key, self.diag, value::font_weight).unwrap_or(fallback)
    }

    /// Texto livre; vazio vira `None`.
    pub fn string(&mut self, section: &str, key: &str) -> Option<String> {
        self.conf.get(section, key).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
    }

    /// Uma das opções de `choices` (sem diferenciar maiúsculas).
    pub fn choice<T: Copy>(&mut self, section: &str, key: &str, choices: &[(&str, T)], fallback: T) -> T {
        self.conf
            .parse_with(section, key, self.diag, |v| {
                let v = v.trim().to_ascii_lowercase();
                choices.iter().find(|(name, _)| *name == v).map(|(_, t)| *t).ok_or_else(|| {
                    let names: Vec<&str> = choices.iter().map(|(n, _)| *n).collect();
                    format!("use uma destas opções: {}", names.join(", "))
                })
            })
            .unwrap_or(fallback)
    }
}
