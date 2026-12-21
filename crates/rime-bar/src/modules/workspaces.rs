//! Workspaces do niri: um botão por workspace; clique foca, rolar troca para o vizinho.

use iced::widget::{button, mouse_area, row, text};
use iced::{mouse, Border, Color, Element, Task};
use rime_core::reader::Reader;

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
    "empty-foreground",
    "active-foreground",
    "active-background",
    "focused-foreground",
    "focused-background",
    "urgent-foreground",
    "urgent-background",
    "hover-background",
];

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
    button_radius: f32,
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
        Self {
            scope: r.choice(s, "output", &[("own", Scope::Own), ("all", Scope::All)], Scope::Own),
            label: r.string(s, "label").unwrap_or_else(|| "{index}".into()),
            show_empty: r.boolean(s, "show-empty", true),
            scroll: r.boolean(s, "scroll", true),
            spacing: r.length(s, "spacing", 4.0),
            button_padding: r.padding(s, "button-padding", [2.0, 8.0]),
            button_radius: r.length(s, "button-radius", 6.0),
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

    fn colors_of(&self, w: &Workspace) -> Colors {
        if w.is_urgent {
            self.urgent
        } else if w.is_focused {
            self.focused
        } else if w.is_active {
            self.active
        } else if w.active_window_id.is_none() {
            self.empty
        } else {
            Colors { foreground: self.common.foreground, background: None }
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
            let Colors { foreground, background } = self.colors_of(w);
            let (hover, radius, is_focused) = (self.hover, self.button_radius, w.is_focused);
            let label = text(self.label_of(w)).size(self.common.font_size).font(ctx.font);
            buttons = buttons.push(
                button(label)
                    .padding(self.button_padding)
                    .on_press(Message::Focus(w.id))
                    .style(move |_, status| {
                        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                        let bg = if hovered && !is_focused { hover.or(background) } else { background };
                        button::Style {
                            background: bg.map(Into::into),
                            text_color: foreground,
                            border: Border { radius: radius.into(), ..Border::default() },
                            ..button::Style::default()
                        }
                    }),
            );
        }
        let area = mouse_area(buttons).interaction(mouse::Interaction::Pointer);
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
