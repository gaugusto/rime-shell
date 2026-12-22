//! Workspaces do niri: um botão por workspace; clique foca, rolar troca para o vizinho.

use iced::widget::{button, container, mouse_area, row, text, Space};
use iced::{mouse, Border, Color, Element, Font, Length, Task};
use rime_core::reader::Reader;
use rime_core::value::Corners;

use super::minwidth;
use super::{Common, Context};
use crate::niri::{self, Workspace};

pub const KEYS: &[&str] = &[
    "output",
    "label",
    "show-empty",
    "scroll",
    "spacing",
    "button-padding",
    "button-radius",
    "button-min-width",
    "button-height",
    "dot-size",
    "active-min-width",
    "focused-min-width",
    "button-border",
    "button-border-width",
    "focused-border",
    "focused-font-weight",
    "empty-foreground",
    "active-foreground",
    "active-background",
    "focused-foreground",
    "focused-background",
    "urgent-foreground",
    "urgent-background",
    "hover-background",
];

/// Diâmetro dos pontos quando `label` é vazio, em múltiplos da fonte.
const DOT_SCALE: f32 = 0.5;

/// Quanto rolar (em linhas) para trocar de workspace. Touchpads mandam pixels.
const SCROLL_STEP_LINES: f32 = 1.0;
const PIXELS_PER_LINE: f32 = 40.0;

#[derive(Debug, Clone)]
pub enum Message {
    Focus(u64),
    Scroll { output: String, lines: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Own,
    All,
}

#[derive(Debug, Clone, Copy)]
struct Colors {
    foreground: Color,
    background: Option<Color>,
}

pub struct Workspaces {
    pub common: Common,
    scope: Scope,
    label: String,
    show_empty: bool,
    scroll: bool,
    spacing: f32,
    button_padding: [f32; 2],
    button_radius: Corners,
    /// Larguras mínimas por estado (0 = só o conteúdo), altura fixa (0 = a do texto).
    button_min: f32,
    active_min: f32,
    focused_min: f32,
    button_height: f32,
    /// Diâmetro dos pontos (`label = ""`); sem valor, metade da fonte.
    dot_size: Option<f32>,
    button_border: Option<Color>,
    button_border_width: f32,
    focused_border: Option<Color>,
    /// Peso da fonte do workspace com foco (`None` = o do módulo).
    focused_weight: Option<u16>,
    empty: Colors,
    active: Colors,
    focused: Colors,
    urgent: Colors,
    hover: Option<Color>,
    scroll_acc: f32,
}

impl Workspaces {
    pub fn from_conf(r: &mut Reader, s: &str, common: Common) -> Self {
        let colors = |r: &mut Reader, fg: &str, bg: Option<&str>, fallback: Color| Colors {
            foreground: r.color_opt(s, fg).map(Into::into).unwrap_or(fallback),
            background: bg.and_then(|bg| r.color_opt(s, bg)).map(Into::into),
        };
        let base = common.foreground;
        // Vazio = o peso do módulo (ver `Common`).
        let focused_weight = r.string(s, "focused-font-weight").is_some().then(|| r.font_weight(s, "focused-font-weight", 400));
        Self {
            scope: r.choice(s, "output", &[("own", Scope::Own), ("all", Scope::All)], Scope::Own),
            // `label = ""` é um valor (pontos); só a chave ausente usa o padrão.
            label: match r.conf.get(s, "label") {
                Some(v) => v.trim().to_string(),
                None => "{index}".into(),
            },
            show_empty: r.boolean(s, "show-empty", true),
            scroll: r.boolean(s, "scroll", true),
            spacing: r.length(s, "spacing", 4.0),
            button_padding: r.padding(s, "button-padding", [2.0, 8.0]),
            button_radius: r.corners(s, "button-radius", Corners { top_left: 6.0, top_right: 6.0, bottom_right: 6.0, bottom_left: 6.0 }),
            button_min: r.length(s, "button-min-width", 0.0).max(0.0),
            active_min: r.length(s, "active-min-width", 0.0).max(0.0),
            focused_min: r.length(s, "focused-min-width", 0.0).max(0.0),
            button_height: r.length(s, "button-height", 0.0).max(0.0),
            dot_size: r.length_opt(s, "dot-size").map(|v| v.max(0.0)),
            button_border: r.color_opt(s, "button-border").map(Into::into),
            button_border_width: r.length(s, "button-border-width", 0.0),
            focused_border: r.color_opt(s, "focused-border").map(Into::into),
            focused_weight,
            empty: colors(r, "empty-foreground", None, base),
            active: colors(r, "active-foreground", Some("active-background"), base),
            focused: colors(r, "focused-foreground", Some("focused-background"), base),
            urgent: colors(r, "urgent-foreground", Some("urgent-background"), base),
            hover: r.color_opt(s, "hover-background").map(Into::into),
            common,
            scroll_acc: 0.0,
        }
    }

    /// Workspaces mostrados na barra do monitor `output`, na ordem.
    fn visible<'a>(&self, state: &'a niri::State, output: &str) -> Vec<&'a Workspace> {
        state
            .workspaces
            .iter()
            .filter(|w| self.scope == Scope::All || w.output.as_deref() == Some(output))
            .filter(|w| self.show_empty || w.active_window_id.is_some() || w.is_active)
            .collect()
    }

    fn label_of(&self, w: &Workspace) -> String {
        let index = w.idx.to_string();
        let name = w.name.clone().unwrap_or_else(|| index.clone());
        self.label.replace("{index}", &index).replace("{name}", &name)
    }

    /// Peso da fonte do botão: o do workspace com foco, se `focused-font-weight` estiver no `.conf`.
    fn weight_of(&self, w: &Workspace, font: Font) -> iced::font::Weight {
        match (w.is_focused, self.focused_weight) {
            (true, Some(weight)) => rime_core::iced_ext::weight(weight),
            _ => font.weight,
        }
    }

    fn colors_of(&self, w: &Workspace, foreground: Color) -> Colors {
        if w.is_urgent {
            self.urgent
        } else if w.is_focused {
            self.focused
        } else if w.is_active {
            self.active
        } else if w.active_window_id.is_none() {
            self.empty
        } else {
            Colors { foreground, background: None }
        }
    }

    /// Na recarga das cores, mantém o acúmulo de rolagem que ainda não virou troca.
    pub fn adopt_state(&mut self, old: &Workspaces) {
        self.scroll_acc = old.scroll_acc;
    }

    pub fn update(&mut self, message: Message, state: &niri::State) -> Task<Message> {
        match message {
            Message::Focus(id) => Task::future(niri::action(niri::focus_workspace(id))).discard(),
            Message::Scroll { output, lines } => {
                // Rolar para baixo (linhas negativas) vai para o próximo workspace.
                self.scroll_acc -= lines;
                if self.scroll_acc.abs() < SCROLL_STEP_LINES {
                    return Task::none();
                }
                let step = self.scroll_acc.signum() as isize;
                self.scroll_acc = 0.0;
                let list = self.visible(state, &output);
                let current = list
                    .iter()
                    .position(|w| w.is_active && w.output.as_deref() == Some(output.as_str()))
                    .or_else(|| list.iter().position(|w| w.is_focused));
                let Some(current) = current else { return Task::none() };
                let next = current as isize + step;
                match usize::try_from(next).ok().and_then(|i| list.get(i)) {
                    Some(w) => Task::future(niri::action(niri::focus_workspace(w.id))).discard(),
                    None => Task::none(),
                }
            }
        }
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let mut buttons = row![].spacing(self.spacing).align_y(iced::Alignment::Center);
        for w in self.visible(ctx.niri, ctx.output) {
            let Colors { foreground, background } = self.colors_of(w, ctx.foreground);
            let (hover, radius, is_focused) = (self.hover, self.button_radius, w.is_focused);
            let (border, border_width) = (
                if is_focused { self.focused_border.or(self.button_border) } else { self.button_border },
                self.button_border_width,
            );
            let border = border.unwrap_or(Color::TRANSPARENT);
            let font = Font { weight: self.weight_of(w, ctx.font), ..ctx.font };
            let min = if is_focused {
                self.focused_min
            } else if w.is_active {
                self.active_min
            } else {
                self.button_min
            };
            let content: Element<'a, Message> = if self.label.is_empty() {
                let dot = self.dot_size.unwrap_or(self.common.font_size * DOT_SCALE);
                Space::new().width(dot).height(dot).into()
            } else {
                text(self.label_of(w)).size(self.common.font_size).font(font).into()
            };
            let content = minwidth::min_box(min, content);
            let content: Element<'a, Message> = if self.button_height > 0.0 {
                container(content).height(Length::Fixed(self.button_height)).align_y(iced::alignment::Vertical::Center).into()
            } else {
                content
            };
            buttons = buttons.push(
                button(content)
                    .padding(self.button_padding)
                    .on_press(Message::Focus(w.id))
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                        let bg = if hovered && !is_focused { hover.or(background) } else { background };
                        button::Style {
                            background: bg.map(Into::into),
                            text_color: foreground,
                            border: Border { color: border, width: border_width, radius: radius.into() },
                            ..button::Style::default()
                        }
                    }),
            );
        }
        buttons.into()
    }

    /// Rolagem sobre o módulo inteiro (com `scroll`), por cima da aparência comum. Cada botão
    /// continua tratando o próprio clique; a área entre eles também rola.
    pub fn actions<'a>(&self, ctx: &Context<'a>, element: Element<'a, Message>) -> Element<'a, Message> {
        let area = mouse_area(element).interaction(mouse::Interaction::Pointer);
        if self.scroll {
            let output = ctx.output.to_string();
            area.on_scroll(move |delta| {
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / PIXELS_PER_LINE,
                };
                Message::Scroll { output: output.clone(), lines }
            })
            .into()
        } else {
            area.into()
        }
    }
}
