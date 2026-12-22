//! Módulos da barra.
//!
//! Para criar um módulo novo:
//! 1. um arquivo `modules/NOME.rs` com o estado, `Message`, `KEYS` (chaves próprias do
//!    `.conf`), `from_conf`, `update`, `view` e, se precisar, `subscription`;
//! 2. uma variante em [`Module`] e em [`ModuleMessage`], e uma linha em [`TYPES`] e em
//!    cada `match` deste arquivo;
//! 3. uma seção `[module.NOME]` com as opções padrão em `rime-bar.conf`.
//!
//! Tudo o que for comum (cores, bordas, espaçamento, fonte) fica em [`Common`] e é aplicado pela
//! barra em volta de cada módulo; o módulo só desenha o próprio conteúdo.

pub mod audio;
pub mod clock;
pub mod cpu;
pub mod memory;
pub mod menu;
pub mod minwidth;
pub mod notifications;
pub mod profile;
pub mod spawn;
pub mod theme;
pub mod usage;
pub mod workspaces;

use iced::widget::container;
use iced::{Border, Color, Element, Font, Length, Padding, Subscription, Task};
use rime_core::conf::Entry;
use rime_core::iced_ext;
use rime_core::reader::Reader;
use rime_core::value::{self, Corners, Sides};
use rime_core::Diagnostics;

use crate::config::Bar;
use crate::niri;

/// Tipos de módulo conhecidos e as chaves próprias de cada um.
pub const TYPES: &[(&str, &[&str])] = &[
    ("audio", audio::KEYS),
    ("clock", clock::KEYS),
    ("cpu", cpu::KEYS),
    ("memory", memory::KEYS),
    ("notifications", notifications::KEYS),
    ("profile", profile::KEYS),
    ("theme", theme::KEYS),
    ("workspaces", workspaces::KEYS),
];

/// Chaves que todo módulo aceita. Só estas valem também no modelo `[module.*]`.
pub const COMMON_KEYS: &[&str] = &[
    "type",
    "foreground",
    "background",
    "border",
    "border-width",
    "radius",
    "padding",
    "min-width",
    "font",
    "font-size",
    "font-weight",
    "hover-background",
    "hover-foreground",
    "fill-height",
];

/// Seção-modelo dos módulos: uma chave comum aqui vale para todo módulo que não a define.
pub const MODULE_MODEL: &str = "module.*";

/// Lê uma chave da `section` e, se ela não existir ali, da `model` (vazio = não definido nela).
/// Vale a precedência das camadas: primeiro a seção (já com o usuário e o perfil por cima do
/// padrão), depois o modelo. Um valor inválido gera aviso e cai na camada anterior, como em
/// [`Reader`]. `model` vazio = sem modelo.
pub fn model_value<T>(
    r: &mut Reader,
    section: &str,
    model: &str,
    key: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Option<T> {
    let conf = r.conf;
    if let Some(v) = chain(r.diag, conf.entry(section, key), section, key, false, &parse) {
        return Some(v);
    }
    if model.is_empty() {
        return None;
    }
    chain(r.diag, conf.entry(model, key), model, key, true, &parse)
}

/// Percorre a cadeia de valores (o mais novo primeiro). `skip_empty` pula valores vazios, que no
/// modelo contam como não definidos.
fn chain<T>(
    diag: &mut Diagnostics,
    mut entry: Option<&Entry>,
    section: &str,
    key: &str,
    skip_empty: bool,
    parse: &impl Fn(&str) -> Result<T, String>,
) -> Option<T> {
    while let Some(e) = entry {
        if !(skip_empty && e.value.trim().is_empty()) {
            match parse(&e.value) {
                Ok(v) => return Some(v),
                Err(err) => diag.warn(format!("{}: [{section}] {key} = {}: {err}", e.origin, e.value)),
            }
        }
        entry = e.previous.as_deref();
    }
    None
}

/// Cor da paleta para uma chave de cor: vazio = `None` (sem cor), senão um nome da paleta (com
/// opacidade, se houver).
pub fn palette_color(palette: &rime_core::Palette, v: &str) -> Result<Option<Color>, String> {
    if v.trim().is_empty() { Ok(None) } else { palette.resolve(v).map(|c| Some(c.into())) }
}

/// O que o módulo recebe da barra para desenhar.
pub struct Context<'a> {
    /// Monitor da barra que está sendo desenhada (ex.: `DP-1`).
    pub output: &'a str,
    pub niri: &'a niri::State,
    pub font: Font,
    /// Destaque ao passar o ponteiro (`None` = desligado). Quando ligado, cada módulo reserva o
    /// padding dele, esteja destacado ou não, então nada muda de lugar ao passar o ponteiro.
    pub hover: Option<Hover>,
    /// A parte da barra ocupa a altura toda (`fill`) ou só a do conteúdo (`fit`, no grupo).
    pub fill: bool,
    /// Cor do texto e do ícone padrão do módulo: a do módulo, ou `hover-foreground` sob o ponteiro.
    /// O `Module::view` preenche este campo; a barra passa o da barra só como ponto de partida.
    pub foreground: Color,
}

/// Fundo arredondado que aparece atrás do conteúdo do módulo sob o ponteiro (`[bar]`
/// `hover-background`, `hover-radius` e `hover-padding`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hover {
    pub background: Color,
    pub radius: f32,
    /// [vertical, horizontal], em volta do conteúdo.
    pub padding: [f32; 2],
}

/// Aparência comum a todos os módulos. Os valores vazios ou ausentes valem o da barra (cores e
/// fonte) ou o padrão de [`Common::from_conf`].
#[derive(Debug, Clone, Copy)]
pub struct Common {
    pub foreground: Color,
    pub background: Option<Color>,
    pub border: Color,
    pub border_width: f32,
    pub radius: Corners,
    pub padding: Sides,
    /// Largura mínima do fundo, em pixels (0 = só o conteúdo).
    pub min_width: f32,
    pub font: Font,
    pub font_size: f32,
    /// Fundo e texto sob o ponteiro (`None` = os da barra, em `hover-background` e as cores).
    pub hover_background: Option<Color>,
    pub hover_foreground: Option<Color>,
    /// `true`: o fundo ocupa a altura da barra; `false`: só a altura do conteúdo.
    pub fill_height: bool,
}

impl Common {
    /// Lê as chaves comuns de `section` (e do modelo `[module.*]` por baixo).
    pub fn from_conf(r: &mut Reader, section: &str, bar: &Bar) -> Self {
        let palette = r.palette;
        let color = |v: &str| palette_color(palette, v);
        let m = MODULE_MODEL;
        let family = model_value(r, section, m, "font", |v| Ok(v.trim().to_string())).unwrap_or_default();
        let weight = model_value(r, section, m, "font-weight", value::font_weight).unwrap_or(bar.font_weight);
        let mut font = if family.is_empty() { bar.font } else { iced_ext::font(Some(&family)) };
        font.weight = iced_ext::weight(weight);
        Self {
            foreground: model_value(r, section, m, "foreground", color).flatten().unwrap_or(bar.foreground),
            background: model_value(r, section, m, "background", color).flatten(),
            border: model_value(r, section, m, "border", color).flatten().unwrap_or(bar.border),
            border_width: model_value(r, section, m, "border-width", value::length).unwrap_or(0.0),
            radius: model_value(r, section, m, "radius", value::corners).unwrap_or_default(),
            padding: model_value(r, section, m, "padding", value::sides).unwrap_or_default(),
            min_width: model_value(r, section, m, "min-width", value::length).unwrap_or(0.0).max(0.0),
            font,
            font_size: model_value(r, section, m, "font-size", value::length).unwrap_or(bar.font_size).max(6.0),
            hover_background: model_value(r, section, m, "hover-background", color).flatten(),
            hover_foreground: model_value(r, section, m, "hover-foreground", color).flatten(),
            fill_height: model_value(r, section, m, "fill-height", value::boolean).unwrap_or(true),
        }
    }

    /// Envolve o conteúdo do módulo com o fundo, a borda e o espaçamento comuns. Com `hover`
    /// ligado, o padding do destaque entra no espaçamento (sempre), e o módulo `hovered` troca o
    /// fundo (e a cor do texto, se `hover-foreground`) e ocupa só a altura do conteúdo. O fundo só
    /// ocupa a altura da barra com `fill-height` e se a parte também for `fill`.
    pub fn wrap<'a, M: 'a>(
        &self,
        content: impl Into<Element<'a, M>>,
        hover: Option<Hover>,
        hovered: bool,
        fill: bool,
    ) -> Element<'a, M> {
        let p = self.padding;
        let padding = match hover {
            Some(h) => Padding {
                top: p.top + h.padding[0],
                right: p.right + h.padding[1],
                bottom: p.bottom + h.padding[0],
                left: p.left + h.padding[1],
            },
            None => p.into(),
        };
        let highlight = hover.filter(|_| hovered);
        let (background, radius, text_color) = match highlight {
            Some(h) => (
                Some(self.hover_background.unwrap_or(h.background)),
                Corners { top_left: h.radius, top_right: h.radius, bottom_right: h.radius, bottom_left: h.radius },
                self.hover_foreground,
            ),
            None => (self.background, self.radius, None),
        };
        // O destaque do ponteiro não muda a altura: o módulo que enche a barra continua cheio.
        let fill = self.fill_height && fill;
        let height = if fill { Length::Fill } else { Length::Shrink };
        let (border, border_width) = (self.border, self.border_width);
        // O mínimo fica dentro do fundo: o fundo (e a borda) cobrem a largura mínima.
        let content = minwidth::min_box(self.min_width, content.into());
        let styled = container(content)
            .padding(padding)
            .center_y(height)
            .style(move |_| container::Style {
                background: background.map(Into::into),
                border: Border { color: border, width: border_width, radius: radius.into() },
                text_color,
                ..container::Style::default()
            });
        styled.into()
    }
}

/// Dá ao conteúdo uma largura mínima: o `Stack` cresce até `min` (um espaço invisível) e nunca
/// fica menor que o conteúdo. Com `min` zero, devolve o conteúdo como está.
pub enum Module {
    Audio(audio::Audio),
    Clock(clock::Clock),
    Cpu(cpu::Cpu),
    Memory(memory::Memory),
    Notifications(notifications::Notifications),
    Profile(profile::Profile),
    Theme(theme::Theme),
    Workspaces(workspaces::Workspaces),
}

#[derive(Debug, Clone)]
pub enum ModuleMessage {
    Audio(audio::Message),
    Clock(clock::Message),
    Cpu(cpu::Message),
    Memory(memory::Message),
    Notifications(notifications::Message),
    Profile(profile::Message),
    Theme(theme::Message),
    Workspaces(workspaces::Message),
}

impl Module {
    /// Cria o módulo do tipo `kind` a partir da seção `section` do `.conf`.
    pub fn build(kind: &str, r: &mut Reader, section: &str, common: Common) -> Option<Self> {
        Some(match kind {
            "audio" => Module::Audio(audio::Audio::from_conf(r, section, common)),
            "clock" => Module::Clock(clock::Clock::from_conf(r, section, common)),
            "cpu" => Module::Cpu(cpu::Cpu::from_conf(r, section, common)),
            "memory" => Module::Memory(memory::Memory::from_conf(r, section, common)),
            "notifications" => {
                Module::Notifications(notifications::Notifications::from_conf(r, section, common))
            }
            "profile" => Module::Profile(profile::Profile::from_conf(r, section, common)),
            "theme" => Module::Theme(theme::Theme::from_conf(r, section, common)),
            "workspaces" => Module::Workspaces(workspaces::Workspaces::from_conf(r, section, common)),
            _ => return None,
        })
    }

    pub fn update(&mut self, message: ModuleMessage, niri: &niri::State) -> Task<ModuleMessage> {
        match (self, message) {
            (Module::Audio(m), ModuleMessage::Audio(msg)) => m.update(msg).map(ModuleMessage::Audio),
            (Module::Clock(m), ModuleMessage::Clock(msg)) => m.update(msg).map(ModuleMessage::Clock),
            (Module::Cpu(m), ModuleMessage::Cpu(msg)) => m.update(msg).map(ModuleMessage::Cpu),
            (Module::Memory(m), ModuleMessage::Memory(msg)) => m.update(msg).map(ModuleMessage::Memory),
            (Module::Notifications(m), ModuleMessage::Notifications(msg)) => {
                m.update(msg).map(ModuleMessage::Notifications)
            }
            (Module::Profile(m), ModuleMessage::Profile(msg)) => m.update(msg).map(ModuleMessage::Profile),
            (Module::Theme(m), ModuleMessage::Theme(msg)) => m.update(msg).map(ModuleMessage::Theme),
            (Module::Workspaces(m), ModuleMessage::Workspaces(msg)) => {
                m.update(msg, niri).map(ModuleMessage::Workspaces)
            }
            _ => Task::none(),
        }
    }

    /// Desenha o módulo. `hovered` é o ponteiro sobre ele nesta barra (só vale se
    /// [`Module::hover_highlight`] for verdadeiro). A fonte do módulo (`font`, `font-weight`)
    /// vale para o texto dele.
    pub fn view<'a>(&'a self, ctx: &Context<'a>, hovered: bool) -> Element<'a, ModuleMessage> {
        let common = *self.common();
        let highlighted = ctx.hover.is_some() && hovered && self.hover_highlight();
        let foreground = match common.hover_foreground {
            Some(color) if highlighted => color,
            _ => common.foreground,
        };
        let local = Context {
            output: ctx.output,
            niri: ctx.niri,
            font: common.font,
            hover: ctx.hover,
            fill: ctx.fill,
            foreground,
        };
        let content: Element<'a, ModuleMessage> = match self {
            Module::Audio(m) => Element::from(m.view(&local)).map(ModuleMessage::Audio),
            Module::Clock(m) => Element::from(m.view(&local)).map(ModuleMessage::Clock),
            Module::Cpu(m) => Element::from(m.view(&local)).map(ModuleMessage::Cpu),
            Module::Memory(m) => Element::from(m.view(&local)).map(ModuleMessage::Memory),
            Module::Notifications(m) => Element::from(m.view(&local)).map(ModuleMessage::Notifications),
            Module::Profile(m) => Element::from(m.view(&local)).map(ModuleMessage::Profile),
            Module::Theme(m) => Element::from(m.view(&local)).map(ModuleMessage::Theme),
            Module::Workspaces(m) => Element::from(m.view(&local)).map(ModuleMessage::Workspaces),
        };
        common.wrap(content, ctx.hover, hovered && self.hover_highlight(), ctx.fill)
    }

    /// A aparência comum do módulo (fundo, padding, cores).
    pub fn common(&self) -> &Common {
        match self {
            Module::Audio(m) => &m.common,
            Module::Clock(m) => &m.common,
            Module::Cpu(m) => &m.common,
            Module::Memory(m) => &m.common,
            Module::Notifications(m) => &m.common,
            Module::Profile(m) => &m.common,
            Module::Theme(m) => &m.common,
            Module::Workspaces(m) => &m.common,
        }
    }

    /// Se o módulo ganha o fundo de destaque ao passar o ponteiro. Todo tipo novo responde
    /// aqui; o padrão é `true`. O workspaces responde `false`: já destaca cada botão dele.
    pub fn hover_highlight(&self) -> bool {
        !matches!(self, Module::Workspaces(_))
    }

    /// Se o módulo está "selecionado" (com o painel dele aberto): a barra desenha um
    /// sublinhado sob ele. Todo tipo novo informa isso aqui; o padrão é `false`.
    pub fn selected(&self) -> bool {
        match self {
            Module::Audio(_) | Module::Cpu(_) | Module::Memory(_) | Module::Workspaces(_) => false,
            Module::Clock(m) => m.selected(),
            Module::Notifications(m) => m.selected(),
            Module::Profile(m) => m.selected(),
            Module::Theme(m) => m.selected(),
        }
    }

    pub fn subscription(&self) -> Subscription<ModuleMessage> {
        match self {
            Module::Audio(m) => m.subscription().map(ModuleMessage::Audio),
            Module::Clock(m) => m.subscription().map(ModuleMessage::Clock),
            Module::Cpu(m) => m.subscription().map(ModuleMessage::Cpu),
            Module::Memory(m) => m.subscription().map(ModuleMessage::Memory),
            Module::Notifications(m) => m.subscription().map(ModuleMessage::Notifications),
            Module::Profile(_) | Module::Theme(_) | Module::Workspaces(_) => Subscription::none(),
        }
    }

    /// Passa o estado vivo de `old` (conexões, status) para este módulo recém-criado, na
    /// recarga: a config é refeita, mas o que o módulo já sabe não se perde.
    pub fn adopt_state(&mut self, old: &Module) {
        match (self, old) {
            (Module::Audio(new), Module::Audio(old)) => new.adopt_state(old),
            (Module::Clock(new), Module::Clock(old)) => new.adopt_state(old),
            (Module::Cpu(new), Module::Cpu(old)) => new.adopt_state(old),
            (Module::Memory(new), Module::Memory(old)) => new.adopt_state(old),
            (Module::Notifications(new), Module::Notifications(old)) => new.adopt_state(old),
            (Module::Profile(new), Module::Profile(old)) => new.adopt_state(old),
            (Module::Theme(new), Module::Theme(old)) => new.adopt_state(old),
            (Module::Workspaces(new), Module::Workspaces(old)) => new.adopt_state(old),
            _ => {}
        }
    }

    /// Estilo do painel, se o módulo abre um (tema e perfil).
    pub fn menu_style(&self) -> Option<&menu::Style> {
        match self {
            Module::Profile(m) => Some(&m.menu),
            Module::Theme(m) => Some(&m.menu),
            _ => None,
        }
    }

    /// Liga ou desliga o painel aberto (módulos de tema e de perfil).
    pub fn set_open(&mut self, open: bool) {
        match self {
            Module::Profile(m) => m.set_open(open),
            Module::Theme(m) => m.set_open(open),
            _ => {}
        }
    }

    /// O módulo de tema, se for um.
    pub fn as_theme_mut(&mut self) -> Option<&mut theme::Theme> {
        match self {
            Module::Theme(m) => Some(m),
            _ => None,
        }
    }
}

/// Chaves próprias de um tipo de módulo.
pub fn keys_of(kind: &str) -> Option<&'static [&'static str]> {
    TYPES.iter().find(|(name, _)| *name == kind).map(|(_, keys)| *keys)
}
