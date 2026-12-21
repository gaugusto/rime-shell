//! Módulos da barra.
//!
//! Para criar um módulo novo:
//! 1. um arquivo `modules/NOME.rs` com o estado, `Message`, `KEYS` (chaves próprias do
//!    `.conf`), `from_conf`, `update`, `view` e, se precisar, `subscription`;
//! 2. uma variante em [`Module`] e em [`ModuleMessage`], e uma linha em [`TYPES`] e em
//!    cada `match` deste arquivo;
//! 3. uma seção `[module.NOME]` com as opções padrão em `rime-bar.conf`.
//!
//! Tudo o que for comum (cores, espaçamento, fonte) fica em [`Common`] e é aplicado pela
//! barra em volta de cada módulo; o módulo só desenha o próprio conteúdo.

pub mod audio;
pub mod clock;
pub mod cpu;
pub mod memory;
pub mod notifications;
pub mod spawn;
pub mod theme;
pub mod usage;
pub mod workspaces;

use iced::widget::container;
use iced::{Border, Color, Element, Font, Length, Subscription, Task};
use rime_core::reader::Reader;

use crate::niri;

/// Tipos de módulo conhecidos e as chaves próprias de cada um.
pub const TYPES: &[(&str, &[&str])] = &[
    ("audio", audio::KEYS),
    ("clock", clock::KEYS),
    ("cpu", cpu::KEYS),
    ("memory", memory::KEYS),
    ("notifications", notifications::KEYS),
    ("theme", theme::KEYS),
    ("workspaces", workspaces::KEYS),
];

/// Chaves que todo módulo aceita.
pub const COMMON_KEYS: &[&str] = &["type", "foreground", "background", "padding", "radius", "font-size"];

/// O que o módulo recebe da barra para desenhar.
pub struct Context<'a> {
    /// Monitor da barra que está sendo desenhada (ex.: `DP-1`).
    pub output: &'a str,
    pub niri: &'a niri::State,
    pub font: Font,
    /// Destaque ao passar o ponteiro (`None` = desligado). Quando ligado, cada módulo reserva o
    /// padding dele, esteja destacado ou não, então nada muda de lugar ao passar o ponteiro.
    pub hover: Option<Hover>,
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

/// Aparência comum a todos os módulos.
#[derive(Debug, Clone, Copy)]
pub struct Common {
    pub foreground: Color,
    pub background: Option<Color>,
    pub padding: [f32; 2],
    pub radius: f32,
    pub font_size: f32,
}

impl Common {
    pub fn from_conf(r: &mut Reader, section: &str, bar_foreground: Color, bar_font_size: f32) -> Self {
        Self {
            foreground: r.color_opt(section, "foreground").map(Into::into).unwrap_or(bar_foreground),
            background: r.color_opt(section, "background").map(Into::into),
            padding: r.padding(section, "padding", [0.0, 0.0]),
            radius: r.length(section, "radius", 0.0),
            font_size: r.length_opt(section, "font-size").unwrap_or(bar_font_size).max(6.0),
        }
    }

    /// Envolve o conteúdo do módulo com o fundo e o espaçamento comuns. Com `hover` ligado, o
    /// padding do destaque entra no espaçamento (sempre), e o módulo `hovered` troca o fundo
    /// pelo do destaque e ocupa só a altura do conteúdo (o fundo não vai de ponta a ponta).
    pub fn wrap<'a, M: 'a>(&self, content: impl Into<Element<'a, M>>, hover: Option<Hover>, hovered: bool) -> Element<'a, M> {
        let padding = match hover {
            Some(h) => [self.padding[0] + h.padding[0], self.padding[1] + h.padding[1]],
            None => self.padding,
        };
        let highlight = hover.filter(|_| hovered);
        let (background, radius) = match highlight {
            Some(h) => (Some(h.background), h.radius),
            None => (self.background, self.radius),
        };
        let height = if highlight.is_some() { Length::Shrink } else { Length::Fill };
        container(content)
            .padding(padding)
            .center_y(height)
            .style(move |_| container::Style {
                background: background.map(Into::into),
                border: Border { radius: radius.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into()
    }
}

pub enum Module {
    Audio(audio::Audio),
    Clock(clock::Clock),
    Cpu(cpu::Cpu),
    Memory(memory::Memory),
    Notifications(notifications::Notifications),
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
            (Module::Theme(m), ModuleMessage::Theme(msg)) => m.update(msg).map(ModuleMessage::Theme),
            (Module::Workspaces(m), ModuleMessage::Workspaces(msg)) => {
                m.update(msg, niri).map(ModuleMessage::Workspaces)
            }
            _ => Task::none(),
        }
    }

    /// Desenha o módulo. `hovered` é o ponteiro sobre ele nesta barra (só vale se
    /// [`Module::hover_highlight`] for verdadeiro).
    pub fn view<'a>(&'a self, ctx: &Context<'a>, hovered: bool) -> Element<'a, ModuleMessage> {
        let content: Element<'a, ModuleMessage> = match self {
            Module::Audio(m) => Element::from(m.view(ctx)).map(ModuleMessage::Audio),
            Module::Clock(m) => Element::from(m.view(ctx)).map(ModuleMessage::Clock),
            Module::Cpu(m) => Element::from(m.view(ctx)).map(ModuleMessage::Cpu),
            Module::Memory(m) => Element::from(m.view(ctx)).map(ModuleMessage::Memory),
            Module::Notifications(m) => Element::from(m.view(ctx)).map(ModuleMessage::Notifications),
            Module::Theme(m) => Element::from(m.view(ctx)).map(ModuleMessage::Theme),
            Module::Workspaces(m) => Element::from(m.view(ctx)).map(ModuleMessage::Workspaces),
        };
        self.common().wrap(content, ctx.hover, hovered && self.hover_highlight())
    }

    /// A aparência comum do módulo (fundo, padding, cores).
    pub fn common(&self) -> &Common {
        match self {
            Module::Audio(m) => &m.common,
            Module::Clock(m) => &m.common,
            Module::Cpu(m) => &m.common,
            Module::Memory(m) => &m.common,
            Module::Notifications(m) => &m.common,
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
            Module::Theme(_) | Module::Workspaces(_) => Subscription::none(),
        }
    }

    /// Passa o estado vivo de `old` (conexões, status) para este módulo recém-criado, na
    /// recarga das cores: a config é refeita, mas o que o módulo já sabe não se perde.
    pub fn adopt_state(&mut self, old: &Module) {
        match (self, old) {
            (Module::Audio(new), Module::Audio(old)) => new.adopt_state(old),
            (Module::Clock(new), Module::Clock(old)) => new.adopt_state(old),
            (Module::Cpu(new), Module::Cpu(old)) => new.adopt_state(old),
            (Module::Memory(new), Module::Memory(old)) => new.adopt_state(old),
            (Module::Notifications(new), Module::Notifications(old)) => new.adopt_state(old),
            (Module::Theme(new), Module::Theme(old)) => new.adopt_state(old),
            (Module::Workspaces(new), Module::Workspaces(old)) => new.adopt_state(old),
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
