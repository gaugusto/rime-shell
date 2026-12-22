//! Estado da barra: uma superfície layer-shell por monitor, os módulos e o estado do niri.

use std::collections::HashSet;
use std::path::PathBuf;

use iced::widget::{container, mouse_area, row, text, Row, Space, Stack};
use iced::{alignment, keyboard, Alignment, Border, Color, Element, Length, Padding, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::{profile, theme as themes, Diagnostics};

use crate::config::{Bar, Config, Group, LayerKind, Position};
use crate::modules::{menu, profile as profile_module, theme, Context, Module, ModuleMessage};
use crate::niri;

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Niri(niri::Event),
    /// Mensagem de um módulo, pelo nome da instância (`[module.NOME]`).
    Module(String, ModuleMessage),
    /// Uma superfície foi fechada pelo layershellev (o monitor sumiu).
    WindowClosed(IcedId),
    /// Algo da aparência mudou (tema, cores, perfil ou o `.conf`): relê tudo.
    AppearanceChanged,
    /// Clique num item do menu; `None` é clique no painel, sem ação.
    MenuPick(Option<String>),
    /// Fecha o menu (clique fora dele ou Esc).
    MenuClose,
    /// O ponteiro entrou no módulo (nome) da barra do monitor (nome).
    HoverEnter(String, String),
    /// O ponteiro saiu do módulo (nome) da barra do monitor (nome).
    HoverLeave(String, String),
}

struct Surface {
    output: String,
    id: IcedId,
}

/// Qual menu está aberto: o de temas ou o de perfis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    Theme,
    Profile,
}

/// Menu aberto por um módulo de tema ou de perfil: uma superfície de tela cheia (transparente) no
/// monitor da barra clicada, com o painel desenhado perto da borda da barra.
struct Menu {
    id: IcedId,
    /// Nome da instância do módulo que o abriu (`[module.NOME]`).
    module: String,
    kind: MenuKind,
    items: Vec<menu::Item>,
    /// Item atual (marcado com a marca do menu).
    current: String,
}

pub struct App {
    config: Config,
    /// `--config` da linha de comando, se veio dele: a recarga lê o mesmo arquivo.
    custom: Option<PathBuf>,
    niri: niri::State,
    surfaces: Vec<Surface>,
    /// Último erro de conexão mostrado (para não repetir a cada nova tentativa).
    last_error: Option<String>,
    menu: Option<Menu>,
    /// Avisos já mostrados: a recarga não repete os que continuam valendo.
    shown_warnings: HashSet<String>,
    /// Módulo sob o ponteiro: (monitor da barra, nome do módulo). Cada barra tem o seu; o
    /// ponteiro só está em uma por vez.
    hovered: Option<(String, String)>,
}

/// Zona exclusiva da barra: só a altura, sem a margem da borda ancorada.
///
/// O compositor já soma a margem da borda à zona que a layer-shell reserva; somar de novo
/// encolhe a área das janelas duas vezes (com `height = 40` e `margin = 10`, a janela ficava 60 px
/// mais baixa que a tela, e não 50 px). A margem da borda oposta não entra em nenhum caso.
pub(crate) fn exclusive_zone(height: u32, exclusive: bool) -> Option<i32> {
    exclusive.then_some(height as i32)
}

impl App {
    /// `shown` são os avisos já impressos na inicialização; `custom` é o `--config`.
    pub fn new(config: Config, custom: Option<PathBuf>, shown: HashSet<String>) -> Self {
        Self {
            config,
            custom,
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
        // Aparência ao vivo: o aviso vem do inotify (rime_core::watch), sem polling. O `.conf`
        // observado é o mesmo que a recarga lê.
        let conf = rime_core::conf_path(crate::PROGRAM, self.custom.as_deref());
        subs.push(
            Subscription::run_with(conf, |path| rime_core::watch::appearance_changes(path.clone()))
                .map(|()| Message::AppearanceChanged),
        );
        if self.menu.is_some() {
            subs.push(iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::MenuClose),
                _ => None,
            }));
        }
        for (name, module) in self.config.names.iter().zip(&self.config.modules) {
            subs.push(module.subscription().with(name.clone()).map(|(name, m)| Message::Module(name, m)));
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
            Message::Module(name, ModuleMessage::Theme(theme::Message::Open(output))) => {
                self.toggle_menu(&name, output)
            }
            Message::Module(name, ModuleMessage::Profile(profile_module::Message::Open(output))) => {
                self.toggle_menu(&name, output)
            }
            Message::Module(name, msg) => match self.config.index_of(&name) {
                Some(i) => {
                    let task = self.config.modules[i].update(msg, &self.niri);
                    task.map(move |m| Message::Module(name.clone(), m))
                }
                None => Task::none(),
            },
            Message::AppearanceChanged => self.reload(),
            Message::MenuPick(None) => Task::none(),
            Message::MenuPick(Some(name)) => {
                let kind = self.menu.as_ref().map(|m| m.kind);
                let chosen = match kind {
                    Some(MenuKind::Profile) => profile::set_profile(&name),
                    _ => themes::set_theme(&name),
                };
                if let Err(e) = chosen {
                    eprintln!("{}: {e}", crate::PROGRAM);
                }
                // O aviso do inotify viria em seguida; recarregar já deixa a troca imediata.
                let close = self.close_menu();
                Task::batch([close, self.reload()])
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

    /// Relê o `.conf`, o perfil e as cores (`rime_core::reload`, sem gravar nada) e refaz a
    /// configuração da barra. Os módulos são casados pelo nome: cada um recebe o estado vivo da
    /// instância de mesmo nome (conexões, leituras, menu aberto), não o da posição antiga. A
    /// superfície só é recriada se mudou o que o compositor precisa saber (posição, camada, altura,
    /// margem, zona exclusiva ou monitores); o resto é redesenhado.
    fn reload(&mut self) -> Task<Message> {
        // Arquivo vazio ou ilegível no meio de uma gravação: mantém o que está na tela. (Só um
        // arquivo que sumiu de vez volta ao padrão.)
        if let Some(path) = rime_core::conf_path(crate::PROGRAM, self.custom.as_deref()) {
            match std::fs::read_to_string(&path) {
                Ok(text) if text.trim().is_empty() => return Task::none(),
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Task::none(),
                _ => {}
            }
        }
        let loaded = rime_core::reload(crate::PROGRAM, crate::DEFAULT_CONF, self.custom.as_deref());
        let mut diag: Diagnostics = loaded.diagnostics;
        let mut config = Config::from_conf(&loaded.conf, &loaded.palette, &mut diag);
        for message in diag.messages() {
            if self.shown_warnings.insert(message.clone()) {
                eprintln!("{}: {message}", crate::PROGRAM);
            }
        }

        let surfaces_changed = self.config.bar.surface_key() != config.bar.surface_key();
        let previous = self.config.take_modules();
        config.adopt_state(&previous);
        self.config = config;

        let mut tasks = Vec::new();
        if let Some(open) = self.menu.as_ref().map(|m| m.module.clone()) {
            match self.config.index_of(&open).and_then(|i| menu_content(&self.config.modules[i])) {
                Some((items, current)) => {
                    if let Some(menu) = self.menu.as_mut() {
                        menu.items = items;
                        menu.current = current;
                    }
                }
                // O módulo que abriu o menu saiu da barra.
                None => tasks.push(self.close_menu()),
            }
        }
        if surfaces_changed {
            tasks.push(self.close_menu());
            tasks.extend(self.surfaces.drain(..).map(|s| Task::done(Message::RemoveWindow(s.id))));
            tasks.push(self.sync_surfaces());
        }
        Task::batch(tasks)
    }

    /// Abre o menu do módulo `module` (tema ou perfil) no monitor `output`; se já houver um, fecha.
    fn toggle_menu(&mut self, module: &str, output: String) -> Task<Message> {
        if self.menu.is_some() {
            return self.close_menu();
        }
        let Some(index) = self.config.index_of(module) else {
            return Task::none();
        };
        let target = &mut self.config.modules[index];
        let kind = match target {
            Module::Theme(_) => MenuKind::Theme,
            Module::Profile(_) => MenuKind::Profile,
            _ => return Task::none(),
        };
        // Relê os temas ao abrir: temas novos na pasta aparecem sem reiniciar a barra.
        if let Some(theme) = target.as_theme_mut() {
            theme.set_current(themes::current_theme());
        }
        target.set_open(true);
        let Some((items, current)) = menu_content(&self.config.modules[index]) else {
            return Task::none();
        };
        let menu = Menu { id: IcedId::unique(), module: module.to_string(), kind, items, current };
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

    /// Tira o menu aberto (se houver) e desmarca o módulo que o abriu.
    fn take_menu(&mut self) -> Option<Menu> {
        let menu = self.menu.take()?;
        if let Some(i) = self.config.index_of(&menu.module) {
            self.config.modules[i].set_open(false);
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
        let m = bar.margin;
        // Margens na ordem da layer-shell: cima, direita, baixo, esquerda. A borda ancorada é a
        // que tem a zona exclusiva.
        let (anchor, margin) = match bar.position {
            Position::Top => (Anchor::Top | Anchor::Left | Anchor::Right, (m.top, m.right, 0.0, m.left)),
            Position::Bottom => (Anchor::Bottom | Anchor::Left | Anchor::Right, (0.0, m.right, m.bottom, m.left)),
        };
        let round = |v: f32| v.round() as i32;
        NewLayerShellSettings {
            size: Some((0, bar.height)),
            layer: match bar.layer {
                LayerKind::Top => Layer::Top,
                LayerKind::Bottom => Layer::Bottom,
                LayerKind::Overlay => Layer::Overlay,
            },
            anchor,
            exclusive_zone: exclusive_zone(bar.height, bar.exclusive),
            margin: Some((round(margin.0), round(margin.1), round(margin.2), round(margin.3))),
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
        let hovered = self.hovered.as_ref().filter(|(o, _)| *o == surface.output).map(|(_, m)| m.as_str());
        let layout = &self.config.layout;
        // Esquerda e direita dividem o espaço igualmente: o centro fica centralizado de verdade.
        let content = row![
            self.part(surface, hovered, &layout.left, 0, Length::Fill, alignment::Horizontal::Left),
            self.part(surface, hovered, &layout.center, 1, Length::Shrink, alignment::Horizontal::Left),
            self.part(surface, hovered, &layout.right, 2, Length::Fill, alignment::Horizontal::Right),
        ]
        .spacing(bar.gap())
        .align_y(Alignment::Center)
        .height(Length::Fill);

        let (background, border, border_width) = (bar.background, bar.border, bar.border_width);
        let (radius, p) = (bar.radius, bar.padding);
        container(content)
            .padding(Padding {
                top: p.top + border_width,
                right: p.right + border_width,
                bottom: p.bottom + border_width,
                left: p.left + border_width,
            })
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

    /// Uma parte da barra (`which`: 0 esquerda, 1 centro, 2 direita): os módulos dela, com o grupo
    /// (fundo, borda, cantos, padding, sombra, espaço e altura). Sem módulos, não desenha nada.
    fn part<'a>(
        &'a self,
        surface: &'a Surface,
        hovered: Option<&str>,
        indices: &[usize],
        which: usize,
        width: Length,
        align: alignment::Horizontal,
    ) -> Element<'a, Message> {
        if indices.is_empty() {
            return Space::new().width(width).height(Length::Fill).into();
        }
        let bar = &self.config.bar;
        let group: &Group = &self.config.groups[which];
        let fill = group.fill_height;
        let ctx = Context {
            output: &surface.output,
            niri: &self.niri,
            font: bar.font,
            hover: bar.hover,
            fill,
            foreground: bar.foreground,
        };
        let mut items: Vec<Element<'a, Message>> = Vec::new();
        for (n, &i) in indices.iter().enumerate() {
            if let (true, Some(sep)) = (n > 0, &bar.separator) {
                items.push(text(sep.clone()).size(bar.font_size).font(bar.font).color(bar.separator_color).into());
            }
            items.push(self.module_element(surface, hovered, i, &ctx));
        }
        let line = Row::with_children(items)
            .spacing(group.spacing.unwrap_or_else(|| bar.gap()))
            .align_y(Alignment::Center)
            .height(if fill { Length::Fill } else { Length::Shrink });
        let (background, border, border_width) = (group.background, group.border, group.border_width);
        let (radius, shadow) = (group.radius, group.shadow);
        let styled = container(line)
            .padding(Padding::from(group.padding))
            .height(if fill { Length::Fill } else { Length::Shrink })
            .style(move |_| container::Style {
                background: background.map(Into::into),
                border: Border {
                    color: border.unwrap_or(Color::TRANSPARENT),
                    width: border_width,
                    radius: radius.into(),
                },
                shadow: shadow.map(Into::into).unwrap_or_default(),
                ..container::Style::default()
            });
        container(styled).width(width).align_x(align).into()
    }

    /// Um módulo da barra, com o destaque do ponteiro e o sublinhado de selecionado.
    fn module_element<'a>(&'a self, surface: &'a Surface, hovered: Option<&str>, index: usize, ctx: &Context<'a>) -> Element<'a, Message> {
        let bar = &self.config.bar;
        let module = &self.config.modules[index];
        let name = &self.config.names[index];
        let is_hovered = hovered == Some(name.as_str());
        let element = module.view(ctx, is_hovered).map({
            let name = name.clone();
            move |m| Message::Module(name.clone(), m)
        });
        // O ponteiro entra/sai pelo mouse_area externo: ele não captura cliques, então os botões e
        // áreas do próprio módulo continuam recebendo tudo.
        let element: Element<'a, Message> = match bar.hover {
            Some(_) if module.hover_highlight() => mouse_area(element)
                .on_enter(Message::HoverEnter(surface.output.clone(), name.clone()))
                .on_exit(Message::HoverLeave(surface.output.clone(), name.clone()))
                .into(),
            _ => element,
        };
        match bar.selected_underline {
            Some(color) if module.selected() => Self::underlined(element, color, bar),
            _ => element,
        }
    }

    /// Sublinhado sob um módulo selecionado: uma linha sobreposta à base (ou ao topo) do módulo.
    /// Fica por cima (no `Stack`), então não muda o tamanho nem a posição de nada na barra.
    /// O conteúdo fica centralizado na altura da barra, mesmo quando ele ocupa só a altura do
    /// próprio conteúdo (módulo destacado): o `Stack` põe os filhos no canto de cima.
    fn underlined<'a>(content: Element<'a, Message>, color: Color, bar: &Bar) -> Element<'a, Message> {
        let content: Element<'a, Message> =
            container(content).height(Length::Fill).align_y(alignment::Vertical::Center).into();
        let (width, radius, inset) = (bar.selected_underline_width, bar.selected_underline_radius, bar.selected_underline_inset);
        // A cor vai no container da linha (altura `width`), não no que ocupa o módulo inteiro.
        let rule = container(iced::widget::Space::new().width(Length::Fill).height(width))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(color.into()),
                border: Border { radius: radius.into(), ..Border::default() },
                ..container::Style::default()
            });
        let rule = container(rule)
            .padding(Padding { top: 0.0, right: inset, bottom: 0.0, left: inset })
            .width(Length::Fill);
        let vertical = match bar.selected_underline_position {
            Position::Top => alignment::Vertical::Top,
            Position::Bottom => alignment::Vertical::Bottom,
        };
        let line = container(rule).width(Length::Fill).height(Length::Fill).align_y(vertical);
        Stack::with_children([content, line.into()]).into()
    }

    /// Superfície do menu: tela cheia e transparente. O painel fica encostado na borda da barra,
    /// do lado do módulo (esquerda, centro ou direita); clique fora do painel fecha.
    fn menu_view(&self, menu: &Menu) -> Element<'_, Message> {
        let Some(index) = self.config.index_of(&menu.module) else {
            return Space::new().into();
        };
        let module = &self.config.modules[index];
        let Some(style) = module.menu_style() else {
            return Space::new().into();
        };
        let bar = &self.config.bar;
        let layout = &self.config.layout;
        let (h_align, side) = if layout.left.contains(&index) {
            (alignment::Horizontal::Left, bar.margin.left + bar.padding.left + self.config.groups[0].padding.left)
        } else if layout.center.contains(&index) {
            (alignment::Horizontal::Center, 0.0)
        } else {
            (alignment::Horizontal::Right, bar.margin.right + bar.padding.right + self.config.groups[2].padding.right)
        };
        // Abaixo (ou acima, na barra de baixo) da barra, com o respiro do menu (`menu-gap`).
        let edge = match bar.position {
            Position::Top => bar.margin.top,
            Position::Bottom => bar.margin.bottom,
        };
        let gap = edge + bar.height as f32 + style.gap;
        let (v_align, padding) = match bar.position {
            Position::Top => (alignment::Vertical::Top, Padding { top: gap, left: side, right: side, bottom: 0.0 }),
            Position::Bottom => (alignment::Vertical::Bottom, Padding { bottom: gap, left: side, right: side, top: 0.0 }),
        };
        let panel = menu::panel(style, &menu.items, &menu.current, module.common().font).map(Message::MenuPick);
        let placed = container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(padding)
            .align_x(h_align)
            .align_y(v_align);
        mouse_area(placed).on_press(Message::MenuClose).into()
    }
}

/// Itens e item atual do menu de um módulo de tema ou de perfil; `None` para os outros módulos.
fn menu_content(module: &Module) -> Option<(Vec<menu::Item>, String)> {
    match module {
        Module::Theme(t) => Some((t.items(), t.current().to_string())),
        Module::Profile(_) => Some((profile_module::Profile::items(), profile_module::Profile::current())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::exclusive_zone;

    #[test]
    fn zona_exclusiva_e_so_a_altura() {
        // Medida no niri aninhado: height 40 + margin 10 reservam 50 px, não 60.
        assert_eq!(exclusive_zone(40, true), Some(40));
        assert_eq!(exclusive_zone(40, false), None);
    }
}
