//! Configuração do rime-bg: a aparência padrão (`[background]`) e as de cada monitor
//! (`[output.NOME]`), que herdam o que não escreverem.

use std::path::PathBuf;
use std::time::Duration;

use iced::{Color, ContentFit};
use rime_core::reader::Reader;
use rime_core::{Conf, Diagnostics, Palette, value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Fill,
    Fit,
    Stretch,
    Center,
}

impl Mode {
    const CHOICES: &[(&str, Mode)] =
        &[("fill", Mode::Fill), ("fit", Mode::Fit), ("stretch", Mode::Stretch), ("center", Mode::Center)];

    pub fn content_fit(self) -> ContentFit {
        match self {
            Mode::Fill => ContentFit::Cover,
            Mode::Fit => ContentFit::Contain,
            Mode::Stretch => ContentFit::Fill,
            Mode::Center => ContentFit::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    Sequential,
    Random,
}

impl Order {
    const CHOICES: &[(&str, Order)] = &[("sequential", Order::Sequential), ("random", Order::Random)];
}

/// Aparência de um monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Arquivo ou pasta de imagens; `None` mostra só a cor.
    pub image: Option<PathBuf>,
    pub mode: Mode,
    pub color: Color,
    /// Com uma pasta: intervalo de troca (`ZERO` não troca).
    pub interval: Duration,
    pub order: Order,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub default: Look,
    pub outputs: Vec<(String, Look)>,
}

impl Config {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let base = Look {
            image: None,
            mode: Mode::Fill,
            color: Color::BLACK,
            interval: Duration::from_secs(1800),
            order: Order::Sequential,
        };
        let default = read_look(&mut r, "background", &base);
        let names: Vec<String> = conf
            .sections()
            .iter()
            .filter_map(|s| s.name.strip_prefix("output.").filter(|n| !n.is_empty() && *n != "*").map(String::from))
            .collect();
        let outputs = names.into_iter().map(|n| (n.clone(), read_look(&mut r, &format!("output.{n}"), &default))).collect();
        Self { default, outputs }
    }

    /// Aparência do monitor (nomes sem diferenciar maiúsculas, como o `[output.NOME]`).
    pub fn look(&self, output: &str) -> &Look {
        self.outputs.iter().find(|(n, _)| n.eq_ignore_ascii_case(output)).map(|(_, l)| l).unwrap_or(&self.default)
    }
}

/// Lê uma seção; chaves ausentes ou vazias herdam de `inherit`.
fn read_look(r: &mut Reader, section: &str, inherit: &Look) -> Look {
    let set = |r: &Reader, key: &str| r.conf.get(section, key).is_some_and(|v| !v.trim().is_empty());

    let image = if set(r, "image") {
        let raw = r.conf.get(section, "image").unwrap_or("").trim().to_string();
        let path = expand_home(&raw);
        if path.exists() {
            Some(path)
        } else {
            let origin = r.conf.entry(section, "image").map(|e| e.origin.to_string()).unwrap_or_default();
            r.diag.warn(format!("{origin}: [{section}] image = {raw}: arquivo ou pasta não encontrado"));
            inherit.image.clone()
        }
    } else {
        inherit.image.clone()
    };

    Look {
        image,
        mode: if set(r, "mode") { r.choice(section, "mode", Mode::CHOICES, inherit.mode) } else { inherit.mode },
        color: r.color_opt(section, "color").map(Into::into).unwrap_or(inherit.color),
        interval: if set(r, "interval") {
            r.conf.parse_with(section, "interval", r.diag, value::duration).unwrap_or(inherit.interval)
        } else {
            inherit.interval
        },
        order: if set(r, "order") { r.choice(section, "order", Order::CHOICES, inherit.order) } else { inherit.order },
    }
}

pub fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest)).unwrap_or_else(|| p.into()),
        None => p.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;
    use rime_core::conf::DEFAULT_SOURCE;

    fn build(user: &str) -> (Config, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, DEFAULT_SOURCE, &mut d);
        let user = Conf::parse(user, "user.conf", &mut d);
        user.warn_unknown_against(&conf, &mut d);
        conf.merge(user);
        (Config::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn defaults() {
        let (c, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(c.default.image, None);
        assert_eq!(c.default.mode, Mode::Fill);
        assert_eq!(c.default.color, Color::from_rgb8(0x24, 0x28, 0x3b)); // fundo do tema tokyonight-storm
        assert_eq!(c.default.interval, Duration::from_secs(1800));
        assert!(c.outputs.is_empty());
    }

    #[test]
    fn outputs_inherit() {
        let dir = std::env::temp_dir();
        let user = format!("[background]\nimage = {}\nmode = fit\n[output.DP-1]\nmode = center\ncolor = accent\n", dir.display());
        let (c, d) = build(&user);
        assert!(d.is_empty(), "{:?}", d.messages());
        let dp1 = c.look("dp-1");
        assert_eq!(dp1.mode, Mode::Center);
        assert_eq!(dp1.image.as_deref(), Some(dir.as_path()));
        assert_eq!(dp1.color, Color::from_rgb8(0x7a, 0xa2, 0xf7));
        assert_eq!(c.look("HDMI-A-1").mode, Mode::Fit);
    }

    #[test]
    fn invalid_values_warn() {
        let (c, d) = build("[background]\nimage = /nao/existe.png\nmode = tile\ninterval = logo\ncolor = #fff\n");
        assert_eq!(d.messages().len(), 4, "{:?}", d.messages());
        assert_eq!(c.default.image, None);
        assert_eq!(c.default.mode, Mode::Fill);
    }
}
