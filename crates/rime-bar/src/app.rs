//! Estado da barra: uma superfície layer-shell por monitor, os módulos e o estado do niri.

use std::collections::HashSet;

use iced::widget::{container, mouse_area, row, Row, Space, Stack};
use iced::{alignment, keyboard, Alignment, Border, Color, Element, Length, Padding, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::{theme as themes, Conf, Diagnostics, Palette};

use crate::config::{Config, LayerKind, Position};
use crate::modules::{theme, Context, Module, ModuleMessage};
use crate::niri;

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Niri(niri::Event),
    Module(usize, ModuleMessage),
    /// Uma superfície foi fechada pelo layershellev (o monitor sumiu).
    WindowClosed(IcedId),
    /// As cores mudaram (tema trocado ou `colors.conf` editado): recarrega a paleta.
    PaletteChanged,
    /// Clique num tema do menu; `None` é clique no painel, sem ação.
    MenuPick(Option<String>),
    /// Fecha o menu (clique fora dele ou Esc).
    MenuClose,
    /// O ponteiro entrou no módulo (índice) da barra do monitor (nome).
    HoverEnter(String, usize),
    /// O ponteiro saiu do módulo (índice) da barra do monitor (nome).
    HoverLeave(String, usize),
}

struct Surface {
    output: String,
    id: IcedId,
}

/// Menu aberto por um módulo de tema: uma superfície de tela cheia (transparente) no monitor
/// da barra clicada, com o painel desenhado perto da borda da barra.
struct Menu {
    id: IcedId,
    /// Índice do módulo de tema em `Config::modules`.
    module: usize,
    themes: Vec<theme::ThemeEntry>,
    current: String,
}

pub struct App {
    config: Config,
    /// `.conf` já carregado (padrão + usuário): a recarga das cores reconverte a partir dele.
    conf: Conf,
    niri: niri::State,
    surfaces: Vec<Surface>,
    /// Último erro de conexão mostrado (para não repetir a cada nova tentativa).
    last_error: Option<String>,
    menu: Option<Menu>,
    /// Avisos já mostrados: a recarga das cores não repete os que continuam valendo.
    shown_warnings: HashSet<String>,
    /// Módulo sob o ponteiro: (monitor da barra, índice em `Config::modules`). Cada barra tem o
    /// seu; o ponteiro só está em uma por vez.
    hovered: Option<(String, usize)>,
}

impl App {
    /// `shown` são os avisos já impressos na inicialização.
    pub fn new(config: Config, conf: Conf, shown: HashSet<String>) -> Self {
        Self {
            config,
            conf,
            niri: niri::State::default(),
            surfaces: Vec::new(),
            last_error: None,
            menu: None,
            shown_warnings: shown,
            hovered: None,
        }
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
        // Cores ao vivo: o aviso vem do inotify (rime_core::watch), sem polling.
        subs.push(Subscription::run(rime_core::watch::palette_changes).map(|()| Message::PaletteChanged));
        if self.menu.is_some() {
            subs.push(iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::MenuClose),
                _ => None,
            }));
        }
        for (i, module) in self.config.modules.iter().enumerate() {
            subs.push(module.subscription().with(i).map(|(i, m)| Message::Module(i, m)));
        }
        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowClosed(id) => {
                if self.menu.as_ref().is_some_and(|m| m.id == id) {
                    // O compositor fechou o menu (monitor sumiu, por exemplo).
                    let _ = self.take_menu();
                }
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
            Message::Module(i, ModuleMessage::Theme(theme::Message::Open(output))) => self.toggle_menu(i, output),
            Message::Module(i, msg) => match self.config.modules.get_mut(i) {
                Some(module) => module.update(msg, &self.niri).map(move |m| Message::Module(i, m)),
                None => Task::none(),
            },
            Message::PaletteChanged => {
                self.reload_colors();
                Task::none()
            }
            Message::MenuPick(None) => Task::none(),
            Message::MenuPick(Some(name)) => {
                if let Err(e) = themes::set_theme(&name) {
                    eprintln!("{}: {e}", crate::PROGRAM);
                }
                // O aviso do inotify viria em seguida; recarregar já deixa a troca imediata.
                self.reload_colors();
                self.close_menu()
            }
            Message::MenuClose => self.close_menu(),
            Message::HoverEnter(output, module) => {
                self.hovered = Some((output, module));
                Task::none()
            }
            Message::HoverLeave(output, module) => {
                // Só limpa se ainda for o módulo que estava sob o ponteiro (a saída de um módulo
                // pode chegar depois da entrada no vizinho).
                if self.hovered.as_ref().is_some_and(|(o, m)| *o == output && *m == module) {
                    self.hovered = None;
                }
                Task::none()
            }
            // Mensagens de controle das superfícies são tratadas pelo iced_layershell.
            _ => Task::none(),
        }
    }

    /// Refaz a paleta e a config a partir do `.conf` já lido. Os módulos mantêm o estado vivo
    /// (conexão do rime-notify, por exemplo); só as cores e o tema atual mudam.
    fn reload_colors(&mut self) {
        let mut diag = Diagnostics::new(crate::PROGRAM);
        let palette = Palette::load(&mut diag);
        let mut config = Config::from_conf(&self.conf, &palette, &mut diag);
        for (new, old) in config.modules.iter_mut().zip(&self.config.modules) {
            new.adopt_state(old);
        }
        for message in diag.messages() {
            if self.shown_warnings.insert(message.clone()) {
                eprintln!("{}: {message}", crate::PROGRAM);
            }
        }
        self.config = config;
    }

    /// Abre o menu de temas do módulo `module` no monitor `output`; se já houver um, fecha.
    fn toggle_menu(&mut self, module: usize, output: String) -> Task<Message> {
        if self.menu.is_some() {
            return self.close_menu();
        }
        let Some(theme) = self.config.modules.get_mut(module).and_then(Module::as_theme_mut) else {
            return Task::none();
        };
        // Relê os temas ao abrir: temas novos na pasta aparecem sem reiniciar a barra.
        let current = themes::current_theme();
        theme.set_current(current.clone());
        theme.set_open(true);
        let menu = Menu { id: IcedId::unique(), module, themes: themes::list_themes().into_iter().map(theme::ThemeEntry::load).collect(), current };
        let settings = NewLayerShellSettings {
            size: Some((0, 0)),
            layer: Layer::Overlay,
            anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
            // -1: ignora as zonas exclusivas da barra, então a superfície cobre a tela inteira
            // (inclusive a barra) e o cálculo do `gap` em `menu_view` vale a partir do topo.
            exclusive_zone: Some(-1),
            margin: None,
            // OnDemand: recebe o teclado (Esc) ao ser clicado, sem roubar o foco de início.
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            output_option: OutputOption::OutputName(output),
            events_transparent: false,
            namespace: Some(crate::PROGRAM.to_string()),
        };
        let id = menu.id;
        self.menu = Some(menu);
        Task::done(Message::NewLayerShell { settings, id })
    }

    fn close_menu(&mut self) -> Task<Message> {
        match self.take_menu() {
            Some(menu) => Task::done(Message::RemoveWindow(menu.id)),
            None => Task::none(),
        }
    }

    /// Tira o menu aberto (se houver) e desmarca o módulo de tema que o abriu.
    fn take_menu(&mut self) -> Option<Menu> {
        let menu = self.menu.take()?;
        if let Some(theme) = self.config.modules.get_mut(menu.module).and_then(Module::as_theme_mut) {
            theme.set_open(false);
        }
        Some(menu)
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
        if let Some(menu) = self.menu.as_ref().filter(|m| m.id == window) {
            return self.menu_view(menu);
        }
        let Some(surface) = self.surfaces.iter().find(|s| s.id == window) else {
            return iced::widget::Space::new().into();
        };
        let bar = &self.config.bar;
        let ctx = Context { output: &surface.output, niri: &self.niri, font: bar.font, hover: bar.hover };
        let hovered = self.hovered.as_ref().filter(|(o, _)| *o == surface.output).map(|(_, m)| *m);
        let gap = bar.gap();
        let part = |indices: &[usize]| -> Row<'_, Message> {
            indices.iter().fold(row![].spacing(gap).align_y(Alignment::Center).height(Length::Fill), |r, &i| {
                let module = &self.config.modules[i];
                let element = module.view(&ctx, hovered == Some(i)).map(move |m| Message::Module(i, m));
                // O ponteiro entra/sai pelo mouse_area externo: ele não captura cliques, então os
                // botões e áreas do próprio módulo continuam recebendo tudo.
                let element = match bar.hover {
                    Some(_) if module.hover_highlight() => mouse_area(element)
                        .on_enter(Message::HoverEnter(surface.output.clone(), i))
                        .on_exit(Message::HoverLeave(surface.output.clone(), i))
                        .into(),
                    _ => element,
                };
                let element = match bar.selected_underline {
                    Some(color) if module.selected() => Self::underlined(element, color, bar.selected_underline_width),
                    _ => element,
                };
                r.push(element)
            })
        };
        let layout = &self.config.layout;
        // Esquerda e direita dividem o espaço igualmente: o centro fica centralizado de verdade.
        let content = row![
            container(part(&layout.left)).width(Length::Fill).align_left(Length::Fill),
            container(part(&layout.center)).width(Length::Shrink),
            container(part(&layout.right)).width(Length::Fill).align_right(Length::Fill),
        ]
        .spacing(gap)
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

    /// Sublinhado sob um módulo selecionado: uma linha sobreposta à base do módulo. Fica por
    /// cima (no `Stack`), então não muda o tamanho nem a posição de nada na barra.
    /// O conteúdo fica centralizado na altura da barra, mesmo quando ele ocupa só a altura do
    /// próprio conteúdo (módulo destacado): o `Stack` põe os filhos no canto de cima.
    fn underlined(content: Element<'_, Message>, color: Color, width: f32) -> Element<'_, Message> {
        let content: Element<'_, Message> =
            container(content).height(Length::Fill).align_y(alignment::Vertical::Center).into();
        // A cor vai no container da linha (altura `width`), não no que ocupa o módulo inteiro.
        let rule = container(Space::new().width(Length::Fill).height(width))
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(color.into()), ..container::Style::default() });
        let line = container(rule).width(Length::Fill).height(Length::Fill).align_y(alignment::Vertical::Bottom);
        Stack::with_children([content, line.into()]).into()
    }

    /// Superfície do menu: tela cheia e transparente. O painel fica encostado na borda da
    /// barra, do lado do módulo (esquerda, centro ou direita); clique fora do painel fecha.
    fn menu_view(&self, menu: &Menu) -> Element<'_, Message> {
        let Some(Module::Theme(theme)) = self.config.modules.get(menu.module) else {
            return Space::new().into();
        };
        let bar = &self.config.bar;
        let layout = &self.config.layout;
        let (h_align, side) = if layout.left.contains(&menu.module) {
            (alignment::Horizontal::Left, bar.margin[1] + bar.padding[1])
        } else if layout.center.contains(&menu.module) {
            (alignment::Horizontal::Center, 0.0)
        } else {
            (alignment::Horizontal::Right, bar.margin[1] + bar.padding[1])
        };
        // Abaixo (ou acima, na barra de baixo) da barra, com um respiro de 4 px.
        let gap = bar.margin[0] + bar.height as f32 + 4.0;
        let (v_align, padding) = match bar.position {
            Position::Top => (alignment::Vertical::Top, Padding { top: gap, left: side, right: side, bottom: 0.0 }),
            Position::Bottom => (alignment::Vertical::Bottom, Padding { bottom: gap, left: side, right: side, top: 0.0 }),
        };
        let panel = theme.menu(&menu.themes, &menu.current, bar.font).map(Message::MenuPick);
        let placed = container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(padding)
            .align_x(h_align)
            .align_y(v_align);
        mouse_area(placed).on_press(Message::MenuClose).into()
    }
}
