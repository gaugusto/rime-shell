//! Opções da barra ([bar]), grupos de cada parte ([group.*]), ordem dos módulos ([layout]) e
//! criação dos módulos ([module.*]).

use std::collections::HashMap;

use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::value::{self, Corners, Shadow, Sides};
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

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
    /// Distância das bordas da tela: cima, direita, baixo, esquerda.
    pub margin: Sides,
    pub exclusive: bool,
    /// Vazio = todos os monitores.
    pub outputs: Vec<String>,
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: Corners,
    pub padding: Sides,
    pub spacing: f32,
    pub font: Font,
    pub font_size: f32,
    /// Texto entre os módulos de uma parte (`None` = nenhum).
    pub separator: Option<String>,
    pub separator_color: Color,
    /// Peso da fonte da barra (100 a 900); os módulos herdam, salvo `font-weight` próprio.
    pub font_weight: u16,
    /// Cor do sublinhado sob o módulo selecionado (`None` = sem sublinhado).
    pub selected_underline: Option<Color>,
    /// Espessura do sublinhado, em pixels.
    pub selected_underline_width: f32,
    /// Cantos arredondados do sublinhado, em pixels.
    pub selected_underline_radius: f32,
    /// Recuo do sublinhado dos dois lados, em pixels.
    pub selected_underline_inset: f32,
    /// Em cima ou embaixo do módulo (`Top`/`Bottom`).
    pub selected_underline_position: Position,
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

    /// O que define a superfície (layer-shell) da barra. Se isto muda na recarga, as barras são
    /// recriadas; se não, só o conteúdo é redesenhado.
    pub fn surface_key(&self) -> SurfaceKey {
        SurfaceKey {
            position: self.position,
            layer: self.layer,
            height: self.height,
            margin: self.margin,
            exclusive: self.exclusive,
            outputs: self.outputs.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceKey {
    position: Position,
    layer: LayerKind,
    height: u32,
    margin: Sides,
    exclusive: bool,
    outputs: Vec<String>,
}

/// Caixa em volta de uma parte da barra (`[group.left]`, `[group.center]`, `[group.right]`).
#[derive(Debug, Clone)]
pub struct Group {
    pub background: Option<Color>,
    pub border: Option<Color>,
    pub border_width: f32,
    pub radius: Corners,
    pub padding: Sides,
    pub shadow: Option<Shadow>,
    /// Espaço entre os módulos do grupo; `None` = o da barra (`[bar] spacing`).
    pub spacing: Option<f32>,
    /// `true`: ocupa a altura da barra; `false`: só a altura do conteúdo.
    pub fill_height: bool,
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
    /// Grupos das partes, na ordem esquerda, centro, direita (veja [`Config::GROUPS`]).
    pub groups: [Group; 3],
    pub layout: Layout,
    /// Nome de cada instância (`[module.NOME]`, ou o tipo), em paralelo a `modules`.
    pub names: Vec<String>,
    pub modules: Vec<Module>,
}

impl Config {
    /// Partes da barra que têm grupo, na ordem de [`Config::groups`].
    pub const GROUPS: [&'static str; 3] = ["left", "center", "right"];

    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let b = "bar";
        let font_weight = r.font_weight(b, "font-weight", 400);
        let mut font = iced_ext::font(conf.get(b, "font"));
        font.weight = iced_ext::weight(font_weight);
        let bar = Bar {
            position: r.choice(b, "position", &[("top", Position::Top), ("bottom", Position::Bottom)], Position::Top),
            layer: r.choice(
                b,
                "layer",
                &[("top", LayerKind::Top), ("bottom", LayerKind::Bottom), ("overlay", LayerKind::Overlay)],
                LayerKind::Top,
            ),
            height: r.integer(b, "height", 12..=400, 32) as u32,
            margin: r.sides(b, "margin", Sides::default()),
            exclusive: r.boolean(b, "exclusive", true),
            outputs: conf.get(b, "outputs").map(value::list).unwrap_or_default(),
            background: r.color_opt(b, "background").map_or(Color::TRANSPARENT, Into::into),
            foreground: r.color(b, "foreground", rime_core::Color::WHITE).into(),
            border: r.color_opt(b, "border").map_or(Color::TRANSPARENT, Into::into),
            border_width: r.length(b, "border-width", 0.0),
            radius: r.corners(b, "radius", Corners::default()),
            padding: r.sides(b, "padding", Sides { top: 0.0, right: 8.0, bottom: 0.0, left: 8.0 }),
            spacing: r.length(b, "spacing", 16.0),
            font,
            font_weight,
            font_size: r.length(b, "font-size", 13.0).max(6.0),
            separator: r.string(b, "separator"),
            separator_color: r.color(b, "separator-color", rime_core::Color::WHITE).into(),
            selected_underline: selected_underline(conf, &mut r, palette),
            selected_underline_width: r.length(b, "selected-underline-width", 2.0),
            selected_underline_radius: r.length(b, "selected-underline-radius", 0.0),
            selected_underline_inset: r.length(b, "selected-underline-inset", 0.0),
            selected_underline_position: r.choice(
                b,
                "selected-underline-position",
                &[("top", Position::Top), ("bottom", Position::Bottom)],
                Position::Bottom,
            ),
            hover: hover(conf, &mut r, palette),
        };
        let groups = Self::GROUPS.map(|part| group(&mut r, part));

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
        validate_groups(conf, r.diag);
        Self { bar, groups, layout, names, modules }
    }

    /// Índice da instância `name` em `modules`.
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// Tira os módulos desta configuração (para passar o estado vivo deles à nova, na recarga).
    pub fn take_modules(&mut self) -> HashMap<String, Module> {
        std::mem::take(&mut self.names).into_iter().zip(std::mem::take(&mut self.modules)).collect()
    }

    /// Passa o estado vivo de `previous` aos módulos de mesmo nome. Casa pelo nome, não pela
    /// posição: uma instância que mudou de lugar na `[layout]` mantém o que sabia.
    pub fn adopt_state(&mut self, previous: &HashMap<String, Module>) {
        for (name, module) in self.names.iter().zip(self.modules.iter_mut()) {
            if let Some(old) = previous.get(name) {
                module.adopt_state(old);
            }
        }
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

/// Grupo da parte `part` (`[group.PART]`, com o modelo `[group.*]` por baixo). Sem chave, vale o
/// padrão: nenhum fundo, sem borda nem sombra, altura cheia e o espaço da barra.
fn group(r: &mut Reader, part: &str) -> Group {
    let section = format!("group.{part}");
    let palette = r.palette;
    let color = |v: &str| modules::palette_color(palette, v);
    let background = modules::model_value(r, &section, "group.*", "background", color).flatten();
    let border = modules::model_value(r, &section, "group.*", "border", color).flatten();
    let border_width = modules::model_value(r, &section, "group.*", "border-width", value::length).unwrap_or(0.0);
    let radius = modules::model_value(r, &section, "group.*", "radius", value::corners).unwrap_or_default();
    let padding = modules::model_value(r, &section, "group.*", "padding", value::sides).unwrap_or_default();
    let spacing = modules::model_value(r, &section, "group.*", "spacing", |v| {
        if v.trim().is_empty() { Ok(None) } else { value::length(v).map(Some) }
    })
    .flatten();
    let fill_height = modules::model_value(r, &section, "group.*", "height", |v| match v.trim() {
        "fill" => Ok(true),
        "fit" => Ok(false),
        _ => Err("use fill (altura da barra) ou fit (altura do conteúdo)".into()),
    })
    .unwrap_or(true);
    let shadow = shadow(r, &section, "group.*", "shadow");
    Group { background, border, border_width, radius, padding, shadow, spacing, fill_height }
}

/// Sombra com as chaves `<prefixo>` (cor), `<prefixo>-blur` e `<prefixo>-offset`. Vazia ou
/// ausente = sem sombra. (`Reader::shadow` lê só as chaves sem prefixo.)
pub fn shadow(r: &mut Reader, section: &str, model: &str, prefix: &str) -> Option<Shadow> {
    let palette = r.palette;
    // `value::Shadow` guarda a cor do rime-core (a sombra é convertida no desenho).
    let color = modules::model_value(r, section, model, prefix, |v| {
        if v.trim().is_empty() { Ok(None) } else { palette.resolve(v).map(Some) }
    })??;
    let blur = modules::model_value(r, section, model, &format!("{prefix}-blur"), value::length).unwrap_or(16.0);
    let offset = modules::model_value(r, section, model, &format!("{prefix}-offset"), value::offset).unwrap_or([4.0, 0.0]);
    Some(Shadow { color, blur, offset })
}

/// Tipo do módulo da seção `[module.NAME]`: a chave `type`, ou o próprio nome.
fn kind_of(conf: &Conf, section: &str, name: &str) -> String {
    conf.get(section, "type").map(str::trim).filter(|t| !t.is_empty()).unwrap_or(name).to_ascii_lowercase()
}

fn build_module(r: &mut Reader, name: &str, bar: &Bar) -> Option<Module> {
    let section = format!("module.{name}");
    let kind = kind_of(r.conf, &section, name);
    modules::keys_of(&kind)?;
    let common = Common::from_conf(r, &section, bar);
    Module::build(&kind, r, &section, common)
}

/// Avisa sobre tipos desconhecidos, chaves que o tipo do módulo não aceita e chaves do modelo
/// `[module.*]` que não são comuns (o modelo só vale para as chaves comuns).
fn validate_module_sections(conf: &Conf, diag: &mut Diagnostics) {
    for section in conf.sections() {
        let Some(name) = section.name.strip_prefix("module.") else { continue };
        if name == "*" {
            for e in section.entries.iter().filter(|e| e.key != "*") {
                if !modules::COMMON_KEYS.contains(&e.key.as_str()) {
                    diag.warn(format!(
                        "{}: [module.*] só vale para as chaves comuns; {} não é (use-a na seção do módulo)",
                        e.origin, e.key
                    ));
                }
            }
            continue;
        }
        let kind = kind_of(conf, &section.name, name);
        let Some(keys) = modules::keys_of(&kind) else {
            if let Some(e) = section.entries.first() {
                diag.warn(format!("{}: [{}]: tipo de módulo desconhecido: {kind}", e.origin, section.name));
            }
            continue;
        };
        // Tema e perfil abrem um painel: as chaves `menu-*` valem para os dois.
        let menu_keys: &[&str] = if matches!(kind.as_str(), "theme" | "profile") { modules::menu::KEYS } else { &[] };
        for e in &section.entries {
            let known = modules::COMMON_KEYS.contains(&e.key.as_str())
                || keys.contains(&e.key.as_str())
                || menu_keys.contains(&e.key.as_str());
            if !known {
                diag.warn(format!(
                    "{}: chave desconhecida em [{}] (módulo {kind}): {}",
                    e.origin, section.name, e.key
                ));
            }
        }
    }
}

/// Avisa sobre seções `[group.X]` que não são uma parte da barra.
fn validate_groups(conf: &Conf, diag: &mut Diagnostics) {
    for section in conf.sections() {
        let Some(part) = section.name.strip_prefix("group.") else { continue };
        if let (true, Some(e)) = (part != "*" && !Config::GROUPS.contains(&part), section.entries.first()) {
            diag.warn(format!("{}: grupo desconhecido: [{}] (use left, center ou right)", e.origin, section.name));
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
        assert_eq!(config.modules.len(), 8);
        assert_eq!((config.layout.left.len(), config.layout.center.len(), config.layout.right.len()), (1, 1, 6));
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
    fn underline_shape_keys() {
        let (config, diag) = load("[bar]\nselected-underline-radius = 2\nselected-underline-inset = 6\nselected-underline-position = top\n");
        assert_eq!(config.bar.selected_underline_radius, 2.0);
        assert_eq!(config.bar.selected_underline_inset, 6.0);
        assert_eq!(config.bar.selected_underline_position, Position::Top);
        assert!(diag.is_empty(), "{:?}", diag.messages());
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
        assert_eq!(config.modules.len(), 3, "workspaces, clock e utc");
        assert_eq!(config.names.len(), config.modules.len());
        let msgs = diag.messages().join("\n");
        assert!(msgs.contains("módulo desconhecido em [layout] right: nada"), "{msgs}");
        assert!(msgs.contains("chave desconhecida em [module.utc] (módulo clock): label"), "{msgs}");
        assert!(msgs.contains("tipo de módulo desconhecido: foo"), "{msgs}");
    }

    fn module<'a>(config: &'a Config, name: &str) -> &'a Module {
        &config.modules[config.index_of(name).unwrap_or_else(|| panic!("sem módulo {name}"))]
    }

    #[test]
    fn model_applies_where_the_section_does_not_define_the_key() {
        let (config, diag) = load("[module.*]\nbackground = surface\nradius = 8\n[module.clock]\nbackground = accent\n");
        assert!(diag.is_empty(), "{:?}", diag.messages());
        let clock = module(&config, "clock").common();
        let cpu = module(&config, "cpu").common();
        // O modelo põe o fundo e o raio em todo módulo, mas o clock define o próprio fundo.
        assert!(cpu.background.is_some());
        assert_ne!(clock.background, cpu.background, "a seção do módulo ganha do modelo");
        assert_eq!(cpu.radius, Corners { top_left: 8.0, top_right: 8.0, bottom_right: 8.0, bottom_left: 8.0 });
        assert_eq!(clock.radius.top_left, 8.0, "o raio vem do modelo");
        // Cor que a seção não define segue a barra (o modelo não repete o padrão).
        assert_eq!(cpu.foreground, config.bar.foreground);
    }

    #[test]
    fn model_only_takes_common_keys() {
        let (_, diag) = load("[module.*]\nformat = \"x\"\n");
        assert!(diag.messages().join("\n").contains("só vale para as chaves comuns"), "{:?}", diag.messages());
    }

    #[test]
    fn module_common_keys_are_read() {
        let (config, diag) = load(
            "[module.cpu]\nmin-width = 40\nfill-height = false\nhover-foreground = accent\nradius = 3 5\n\
             padding = 1 2 3 4\nborder = accent\nborder-width = 1\nfont-weight = 700\nfont-size = 11\n",
        );
        assert!(diag.is_empty(), "{:?}", diag.messages());
        let c = module(&config, "cpu").common();
        assert_eq!(c.min_width, 40.0);
        assert!(!c.fill_height);
        assert!(c.hover_foreground.is_some());
        assert_eq!(c.radius, Corners { top_left: 3.0, top_right: 3.0, bottom_right: 5.0, bottom_left: 5.0 }, "2 valores: cima e baixo");
        assert_eq!(c.padding, Sides { top: 1.0, right: 2.0, bottom: 3.0, left: 4.0 });
        assert_eq!(c.border_width, 1.0);
        assert_eq!(c.font_size, 11.0);
        assert_eq!(c.font.weight, rime_core::iced_ext::weight(700));
        // Sem nada escrito, o módulo segue a barra.
        let (config, _) = load("");
        let c = module(&config, "cpu").common();
        assert_eq!(c.font.weight, rime_core::iced_ext::weight(400));
        assert!(c.fill_height && c.min_width == 0.0 && c.hover_background.is_none());
    }

    #[test]
    fn module_icon_and_text_keys() {
        let (config, diag) = load(
            "[module.cpu]\nshow-icon = false\nicon-position = right\nshow-text = false\nicon-color = accent\n\
             [module.perfil]\ntype = profile\nshow-text = true\n[layout]\nright = cpu, perfil\n",
        );
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert!(config.index_of("perfil").is_some());
        let (_, diag) = load("[module.cpu]\nshow-icon = talvez\n");
        assert!(diag.messages().join("\n").contains("show-icon"), "{:?}", diag.messages());
    }

    #[test]
    fn theme_and_profile_share_the_menu_keys() {
        let (config, diag) = load(
            "[module.theme]\nmenu-width = 200\nmenu-swatches = false\n\
             [module.perfil]\ntype = profile\nmenu-shadow = background\nmenu-shadow-blur = 4\n[layout]\nright = theme, perfil\n",
        );
        assert!(diag.is_empty(), "{:?}", diag.messages());
        let style = module(&config, "perfil").menu_style().expect("perfil abre menu");
        assert_eq!(module(&config, "theme").menu_style().expect("tema abre menu").width, 200.0);
        let shadow = style.shadow.expect("perfil com sombra");
        assert_eq!(shadow.blur, 4.0);
    }

    #[test]
    fn groups_default_to_the_bar_and_follow_the_model() {
        let (config, diag) = load("");
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert!(config.groups.iter().all(|g| g.background.is_none() && g.padding == Sides::default() && g.fill_height));
        assert!(config.groups.iter().all(|g| g.spacing.is_none() && g.shadow.is_none()));

        let (config, diag) = load(
            "[group.*]\npadding = 4 6\nbackground = surface\n[group.center]\npadding = 2\nheight = fit\nspacing = 8\n\
             [group.left]\nshadow = background\nshadow-blur = 10\n",
        );
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert_eq!(config.groups[0].padding, Sides { top: 4.0, right: 6.0, bottom: 4.0, left: 6.0 });
        assert_eq!(config.groups[1].padding, Sides { top: 2.0, right: 2.0, bottom: 2.0, left: 2.0 }, "a parte ganha do modelo");
        assert!(!config.groups[1].fill_height);
        assert_eq!(config.groups[1].spacing, Some(8.0));
        assert!(config.groups[0].background.is_some() && config.groups[2].background.is_some());
        assert_eq!(config.groups[0].shadow.map(|s| s.blur), Some(10.0));
        assert!(config.groups[2].shadow.is_none(), "sombra só onde a cor foi dada");

        let (_, diag) = load("[group.meio]\npadding = 1\n");
        assert!(diag.messages().join("\n").contains("grupo desconhecido"), "{:?}", diag.messages());
        let (_, diag) = load("[group.left]\nheight = nada\n");
        assert!(diag.messages().join("\n").contains("use fill"), "{:?}", diag.messages());
    }

    #[test]
    fn bar_shape_keys() {
        let (config, diag) = load(
            "[bar]\nradius = 12 4\npadding = 2 10 2 4\nmargin = 4 8\nfont-weight = 600\nseparator = \"|\"\n\
             separator-color = accent\nselected-underline-position = top\n",
        );
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert_eq!(config.bar.radius, Corners { top_left: 12.0, top_right: 12.0, bottom_right: 4.0, bottom_left: 4.0 });
        assert_eq!(config.bar.padding, Sides { top: 2.0, right: 10.0, bottom: 2.0, left: 4.0 });
        assert_eq!(config.bar.margin, Sides { top: 4.0, right: 8.0, bottom: 4.0, left: 8.0 });
        assert_eq!(config.bar.font_weight, 600);
        assert_eq!(config.bar.separator.as_deref(), Some("|"));
        assert_eq!(config.bar.selected_underline_position, Position::Top);
        let (config, _) = load("");
        assert!(config.bar.separator.is_none(), "padrão: sem separador");
    }

    #[test]
    fn surface_changes_only_for_surface_keys() {
        let (base, _) = load("");
        let (look, _) = load("[bar]\nbackground = surface\nradius = 8\nspacing = 4\nseparator = \"|\"\n");
        assert_eq!(base.bar.surface_key(), look.bar.surface_key(), "aparência não recria a superfície");
        let (margin, _) = load("[bar]\nmargin = 4\n");
        assert_ne!(base.bar.surface_key(), margin.bar.surface_key());
        let (height, _) = load("[bar]\nheight = 40\n");
        assert_ne!(base.bar.surface_key(), height.bar.surface_key());
        let (outputs, _) = load("[bar]\noutputs = DP-1\n");
        assert_ne!(base.bar.surface_key(), outputs.bar.surface_key());
        let (layer, _) = load("[bar]\nlayer = overlay\n");
        assert_ne!(base.bar.surface_key(), layer.bar.surface_key());
    }

    #[test]
    fn state_follows_the_instance_name_across_a_reload() {
        let (mut old, _) = load("[layout]\nright = theme, cpu\n");
        let theme = old.index_of("theme").expect("theme");
        old.modules[theme].set_open(true);
        let previous = old.take_modules();
        assert!(old.modules.is_empty(), "o estado foi tirado da configuração antiga");

        // Mesmo módulo, outra posição e um vizinho novo: o aberto continua aberto.
        let (mut new, diag) = load("[layout]\nright = perfil, cpu, theme\n[module.perfil]\ntype = profile\n");
        assert!(diag.is_empty(), "{:?}", diag.messages());
        new.adopt_state(&previous);
        let theme = new.index_of("theme").expect("theme");
        assert_eq!(new.layout.right.iter().position(|&i| i == theme), Some(2), "mudou de lugar");
        assert!(new.modules[theme].selected(), "o menu aberto segue o módulo pelo nome");
        let perfil = new.index_of("perfil").expect("perfil");
        assert!(!new.modules[perfil].selected());
    }

    #[test]
    fn profile_module_is_known_and_opens_a_menu() {
        let (config, diag) = load("[layout]\nright = cpu, memory, audio, theme, profile, notifications\n");
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert_eq!(config.layout.right.len(), 6);
        let index = config.index_of("profile").expect("profile no padrão");
        assert!(module(&config, "profile").menu_style().is_some());
        assert_eq!(config.layout.right[4], index, "entre theme e notifications");
        assert_eq!(config.layout.right[3], config.index_of("theme").unwrap());
        assert_eq!(config.layout.right[5], config.index_of("notifications").unwrap());
    }

    #[test]
    fn workspaces_new_keys() {
        let (config, diag) = load(
            "[module.workspaces]\nbutton-min-width = 20\nbutton-height = 24\nactive-min-width = 30\n\
             focused-min-width = 40\nbutton-border = accent\nbutton-border-width = 1\nfocused-border = accent\n\
             focused-font-weight = 700\nlabel = \"\"\nbutton-radius = 12 4\n",
        );
        assert!(diag.is_empty(), "{:?}", diag.messages());
        assert!(module(&config, "workspaces").common().font.weight == rime_core::iced_ext::weight(400));
        let (_, diag) = load("[module.workspaces]\nfocused-font-weight = forte\n");
        assert!(diag.messages().join("\n").contains("focused-font-weight"), "{:?}", diag.messages());
    }
}
