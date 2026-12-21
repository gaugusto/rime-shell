//! Opções da barra ([bar]), ordem dos módulos ([layout]) e criação dos módulos ([module.*]).

use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::{iced_ext, value, Conf, Diagnostics, Palette};

use crate::modules::{self, Common, Hover, Module};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    Top,
    Bottom,
    Overlay,
}

#[derive(Debug, Clone)]
pub struct Bar {
    pub position: Position,
    pub layer: LayerKind,
    pub height: u32,
    /// [vertical, horizontal]
    pub margin: [f32; 2],
    pub exclusive: bool,
    /// Vazio = todos os monitores.
    pub outputs: Vec<String>,
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: f32,
    pub padding: [f32; 2],
    pub spacing: f32,
    pub font: Font,
    pub font_size: f32,
    /// Cor do sublinhado sob o módulo selecionado (`None` = sem sublinhado).
    pub selected_underline: Option<Color>,
    /// Espessura do sublinhado, em pixels.
    pub selected_underline_width: f32,
    /// Destaque ao passar o ponteiro sobre um módulo (`None` = desligado).
    pub hover: Option<Hover>,
}

impl Bar {
    /// Espaço entre os módulos na linha. Com o destaque ligado, cada módulo já leva o padding
    /// do destaque dos dois lados; o espaço entre os conteúdos continua sendo `spacing`.
    pub fn gap(&self) -> f32 {
        match self.hover {
            Some(h) => (self.spacing - 2.0 * h.padding[1]).max(0.0),
            None => self.spacing,
        }
    }
}

/// Índices em `Config::modules`, por parte da barra.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub left: Vec<usize>,
    pub center: Vec<usize>,
    pub right: Vec<usize>,
}

pub struct Config {
    pub bar: Bar,
    pub layout: Layout,
    pub modules: Vec<Module>,
}

impl Config {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let b = "bar";
        let bar = Bar {
            position: r.choice(b, "position", &[("top", Position::Top), ("bottom", Position::Bottom)], Position::Top),
            layer: r.choice(
                b,
                "layer",
                &[("top", LayerKind::Top), ("bottom", LayerKind::Bottom), ("overlay", LayerKind::Overlay)],
                LayerKind::Top,
            ),
            height: r.integer(b, "height", 12..=400, 32) as u32,
            margin: r.padding(b, "margin", [0.0, 0.0]),
            exclusive: r.boolean(b, "exclusive", true),
            outputs: conf.get(b, "outputs").map(value::list).unwrap_or_default(),
            background: r.color(b, "background", rime_core::Color::BLACK).into(),
            foreground: r.color(b, "foreground", rime_core::Color::WHITE).into(),
            border: r.color(b, "border", rime_core::Color::BLACK).into(),
            border_width: r.length(b, "border-width", 0.0),
            radius: r.length(b, "radius", 0.0),
            padding: r.padding(b, "padding", [0.0, 8.0]),
            spacing: r.length(b, "spacing", 16.0),
            font: iced_ext::font(conf.get(b, "font")),
            font_size: r.length(b, "font-size", 13.0).max(6.0),
            selected_underline: selected_underline(conf, &mut r, palette),
            selected_underline_width: r.length(b, "selected-underline-width", 2.0),
            hover: hover(conf, &mut r, palette),
        };

        let mut modules: Vec<Module> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut layout = Layout::default();
        for (part, target) in [("left", &mut layout.left), ("center", &mut layout.center), ("right", &mut layout.right)] {
            let origin = conf.entry("layout", part).map(|e| e.origin.to_string()).unwrap_or_default();
            for name in conf.get("layout", part).map(value::list).unwrap_or_default() {
                let name = name.to_ascii_lowercase();
                if let Some(i) = names.iter().position(|n| *n == name) {
                    target.push(i); // o mesmo módulo em dois lugares: mesma instância
                    continue;
                }
                match build_module(&mut r, &name, &bar) {
                    Some(module) => {
                        names.push(name);
                        modules.push(module);
                        target.push(modules.len() - 1);
                    }
                    None => r.diag.warn(format!(
                        "{origin}: módulo desconhecido em [layout] {part}: {name} (crie [module.{name}] com `type =` um de: {})",
                        modules::TYPES.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(", ")
                    )),
                }
            }
        }
        validate_module_sections(conf, r.diag);
        Self { bar, layout, modules }
    }
}

/// `selected-underline`: ausente = a cor `accent`; vazia = sem sublinhado; senão, um nome da
/// paleta.
fn selected_underline(conf: &Conf, r: &mut Reader, palette: &Palette) -> Option<Color> {
    match conf.get("bar", "selected-underline") {
        None => palette.get("accent").map(Into::into),
        Some(_) => r.color_opt("bar", "selected-underline").map(Into::into),
    }
}

/// `hover-background`: ausente = a cor `selection`; vazia = sem destaque; senão, um nome da
/// paleta (um nome inválido gera aviso e fica com `selection`).
fn hover(conf: &Conf, r: &mut Reader, palette: &Palette) -> Option<Hover> {
    let default: Option<Color> = palette.get("selection").map(Into::into);
    let background = match conf.get("bar", "hover-background") {
        None => default,
        Some(v) if v.trim().is_empty() => None,
        Some(_) => r.color_opt("bar", "hover-background").map(Into::into).or(default),
    }?;
    Some(Hover {
        background,
        radius: r.length("bar", "hover-radius", 6.0),
        padding: r.padding("bar", "hover-padding", [2.0, 8.0]),
    })
}

/// Tipo do módulo da seção `[module.NAME]`: a chave `type`, ou o próprio nome.
fn kind_of(conf: &Conf, section: &str, name: &str) -> String {
    conf.get(section, "type").map(str::trim).filter(|t| !t.is_empty()).unwrap_or(name).to_ascii_lowercase()
}

fn build_module(r: &mut Reader, name: &str, bar: &Bar) -> Option<Module> {
    let section = format!("module.{name}");
    let kind = kind_of(r.conf, &section, name);
    modules::keys_of(&kind)?;
    let common = Common::from_conf(r, &section, bar.foreground, bar.font_size);
    Module::build(&kind, r, &section, common)
}

/// Avisa sobre tipos desconhecidos e chaves que o tipo do módulo não aceita.
fn validate_module_sections(conf: &Conf, diag: &mut Diagnostics) {
    for section in conf.sections() {
        let Some(name) = section.name.strip_prefix("module.") else { continue };
        if name == "*" {
            continue;
        }
        let kind = kind_of(conf, &section.name, name);
        let Some(keys) = modules::keys_of(&kind) else {
            if let Some(e) = section.entries.first() {
                diag.warn(format!("{}: [{}]: tipo de módulo desconhecido: {kind}", e.origin, section.name));
            }
            continue;
        };
        for e in &section.entries {
            if !modules::COMMON_KEYS.contains(&e.key.as_str()) && !keys.contains(&e.key.as_str()) {
                diag.warn(format!(
                    "{}: chave desconhecida em [{}] (módulo {kind}): {}",
                    e.origin, section.name, e.key
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(user: &str) -> (Config, Diagnostics) {
        let mut diag = Diagnostics::new("rime-bar");
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut diag);
        let user = Conf::parse(user, "user.conf", &mut diag);
        user.warn_unknown_against(&conf, &mut diag);
        conf.merge(user);
        let colors = Conf::parse(rime_core::colors::DEFAULT_COLORS, "cores", &mut diag);
        let palette = Palette::from_conf(&colors, &mut diag);
        let config = Config::from_conf(&conf, &palette, &mut diag);
        (config, diag)
    }

    #[test]
    fn defaults_are_clean() {
        let (config, diag) = load("");
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert_eq!(config.modules.len(), 7);
        assert_eq!((config.layout.left.len(), config.layout.center.len(), config.layout.right.len()), (1, 1, 5));
    }

    #[test]
    fn selected_underline_keys() {
        let (config, diag) = load("");
        assert!(config.bar.selected_underline.is_some(), "padrão: accent");
        assert_eq!(config.bar.selected_underline_width, 2.0);
        assert!(diag.is_empty(), "{:?}", diag.messages());

        let (config, diag) = load("[bar]\nselected-underline = \"\"\nselected-underline-width = 4\n");
        assert!(config.bar.selected_underline.is_none(), "vazio desliga");
        assert_eq!(config.bar.selected_underline_width, 4.0);
        assert!(diag.is_empty(), "{:?}", diag.messages());

        // Valor inválido: aviso, e o sublinhado mantém o padrão (accent).
        let (config, diag) = load("[bar]\nselected-underline = nao-existe\n");
        assert!(config.bar.selected_underline.is_some());
        assert!(diag.messages().join("\n").contains("nao-existe"), "{:?}", diag.messages());
    }

    #[test]
    fn hover_keys() {
        let (config, diag) = load("");
        let hover = config.bar.hover.expect("padrão: selection");
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert_eq!((hover.radius, hover.padding), (6.0, [2.0, 8.0]));
        assert_eq!(config.bar.gap(), config.bar.spacing - 16.0, "o destaque tira o padding do espaço");

        let (config, diag) = load("[bar]\nhover-background = \"\"\n");
        assert!(config.bar.hover.is_none(), "vazio desliga");
        assert_eq!(config.bar.gap(), config.bar.spacing, "sem destaque, o espaço é o de sempre");
        assert!(diag.is_empty(), "{:?}", diag.messages());

        let (config, diag) = load("[bar]\nhover-radius = 4\nhover-padding = 1 6\n");
        let hover = config.bar.hover.expect("ligado");
        assert_eq!((hover.radius, hover.padding), (4.0, [1.0, 6.0]));
        assert!(diag.is_empty(), "{:?}", diag.messages());

        // Nome inválido: aviso, e o destaque mantém o padrão (selection).
        let (config, diag) = load("[bar]\nhover-background = nao-existe\n");
        assert!(config.bar.hover.is_some());
        assert!(diag.messages().join("\n").contains("nao-existe"), "{:?}", diag.messages());
    }

    #[test]
    fn instances_and_validation() {
        let (config, diag) = load(
            "[layout]\nright = utc, clock, nada\n\
             [module.utc]\ntype = clock\nformat = \"%H:%M\"\nlabel = x\n\
             [module.coisa]\ntype = foo\nx = 1\n",
        );
        // workspaces, clock (center), utc; "clock" em right reaproveita a instância.
        assert_eq!(config.modules.len(), 3);
        assert_eq!(config.layout.right, vec![2, 1]);
        let msgs = diag.messages().join("\n");
        assert!(msgs.contains("módulo desconhecido em [layout] right: nada"), "{msgs}");
        assert!(msgs.contains("chave desconhecida em [module.utc] (módulo clock): label"), "{msgs}");
        assert!(msgs.contains("tipo de módulo desconhecido: foo"), "{msgs}");
    }
}
