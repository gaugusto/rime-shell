//! Estado da barra: uma superfície layer-shell por monitor, os módulos e o estado do niri.

use iced::widget::{container, row, Row};
use iced::{Alignment, Border, Element, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;

use crate::config::{Config, LayerKind, Position};
use crate::modules::{Context, ModuleMessage};
use crate::niri;

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Niri(niri::Event),
    Module(usize, ModuleMessage),
    /// Uma superfície foi fechada pelo layershellev (o monitor sumiu).
    WindowClosed(IcedId),
}

struct Surface {
    output: String,
    id: IcedId,
}

pub struct App {
    config: Config,
    niri: niri::State,
    surfaces: Vec<Surface>,
    /// Último erro de conexão mostrado (para não repetir a cada nova tentativa).
    last_error: Option<String>,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self { config, niri: niri::State::default(), surfaces: Vec::new(), last_error: None }
    }

    pub fn namespace() -> String {
        crate::PROGRAM.to_string()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // O niri é sempre ouvido: além dos módulos, é por ele que a barra sabe os monitores.
        let mut subs = vec![
            Subscription::run(niri::events).map(Message::Niri),
            iced::window::close_events().map(Message::WindowClosed),
        ];
        for (i, module) in self.config.modules.iter().enumerate() {
            subs.push(module.subscription().with(i).map(|(i, m)| Message::Module(i, m)));
        }
        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowClosed(id) => {
                // Fechamentos pedidos pelo próprio app (RemoveWindow) já tiraram o id de
                // `surfaces`; só o que ainda consta aqui é uma queda externa (monitor que sumiu).
                let before = self.surfaces.len();
                self.surfaces.retain(|s| s.id != id);
                if self.surfaces.len() == before {
                    return Task::none();
                }
                // Recria a barra se o niri ainda listar o monitor.
                self.sync_surfaces()
            }
            Message::Niri(niri::Event::Workspaces(list)) => {
                if self.last_error.take().is_some() {
                    eprintln!("{}: conectado ao niri", crate::PROGRAM);
                }
                self.niri.workspaces = list;
                self.niri.connected = true;
                self.sync_surfaces()
            }
            Message::Niri(niri::Event::Disconnected(error)) => {
                self.niri.connected = false;
                if self.last_error.as_ref() != Some(&error) {
                    eprintln!("{}: {error}; tentando de novo…", crate::PROGRAM);
                    self.last_error = Some(error);
                }
                Task::none()
            }
            Message::Module(i, msg) => match self.config.modules.get_mut(i) {
                Some(module) => module.update(msg, &self.niri).map(move |m| Message::Module(i, m)),
                None => Task::none(),
            },
            // Mensagens de controle das superfícies são tratadas pelo iced_layershell.
            _ => Task::none(),
        }
    }

    /// Cria barras para monitores novos e remove as de monitores que sumiram.
    fn sync_surfaces(&mut self) -> Task<Message> {
        let wanted: Vec<String> = self
            .niri
            .outputs()
            .into_iter()
            .filter(|o| self.config.bar.outputs.is_empty() || self.config.bar.outputs.iter().any(|w| w == o))
            .collect();
        let mut tasks = Vec::new();
        self.surfaces.retain(|s| {
            let keep = wanted.contains(&s.output);
            if !keep {
                tasks.push(Task::done(Message::RemoveWindow(s.id)));
            }
            keep
        });
        for output in wanted {
            if self.surfaces.iter().any(|s| s.output == output) {
                continue;
            }
            let id = IcedId::unique();
            tasks.push(Task::done(Message::NewLayerShell { settings: self.layer_settings(&output), id }));
            self.surfaces.push(Surface { output, id });
        }
        Task::batch(tasks)
    }

    fn layer_settings(&self, output: &str) -> NewLayerShellSettings {
        let bar = &self.config.bar;
        let [v, h] = bar.margin.map(|m| m.round() as i32);
        let (anchor, margin) = match bar.position {
            Position::Top => (Anchor::Top | Anchor::Left | Anchor::Right, (v, h, 0, h)),
            Position::Bottom => (Anchor::Bottom | Anchor::Left | Anchor::Right, (0, h, v, h)),
        };
        NewLayerShellSettings {
            size: Some((0, bar.height)),
            layer: match bar.layer {
                LayerKind::Top => Layer::Top,
                LayerKind::Bottom => Layer::Bottom,
                LayerKind::Overlay => Layer::Overlay,
            },
            anchor,
            exclusive_zone: bar.exclusive.then_some(bar.height as i32),
            margin: Some(margin),
            keyboard_interactivity: KeyboardInteractivity::None,
            output_option: OutputOption::OutputName(output.to_string()),
            events_transparent: false,
            namespace: Some(crate::PROGRAM.to_string()),
        }
    }

    pub fn view(&self, window: IcedId) -> Element<'_, Message> {
        let Some(surface) = self.surfaces.iter().find(|s| s.id == window) else {
            return iced::widget::Space::new().into();
        };
        let bar = &self.config.bar;
        let ctx = Context { output: &surface.output, niri: &self.niri, font: bar.font };
        let part = |indices: &[usize]| -> Row<'_, Message> {
            indices.iter().fold(row![].spacing(bar.spacing).align_y(Alignment::Center).height(Length::Fill), |r, &i| {
                r.push(self.config.modules[i].view(&ctx).map(move |m| Message::Module(i, m)))
            })
        };
        let layout = &self.config.layout;
        // Esquerda e direita dividem o espaço igualmente: o centro fica centralizado de verdade.
        let content = row![
            container(part(&layout.left)).width(Length::Fill).align_left(Length::Fill),
            container(part(&layout.center)).width(Length::Shrink),
            container(part(&layout.right)).width(Length::Fill).align_right(Length::Fill),
        ]
        .spacing(bar.spacing)
        .align_y(Alignment::Center)
        .height(Length::Fill);

        let (background, border, border_width, radius) = (bar.background, bar.border, bar.border_width, bar.radius);
        container(content)
            .padding([bar.padding[0] + border_width, bar.padding[1] + border_width])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border { color: border, width: border_width, radius: radius.into() },
                text_color: None,
                ..container::Style::default()
            })
            .into()
    }
}
