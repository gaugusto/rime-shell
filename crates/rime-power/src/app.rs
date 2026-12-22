//! Interface: o conjunto de botões (uma linha, uma coluna ou uma grade, com título e painel
//! opcionais) numa superfície layer-shell de tela cheia, sobre o fundo (a imagem do monitor
//! desfocada, ou a área de trabalho) escurecido. Um clique fora dos botões fecha; Esc fecha.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use iced::keyboard::{self, key::Named, Key};
use iced::widget::{column, container, image, mouse_area, row, stack, svg, text, Space};
use iced::{alignment, event, window, Color, ContentFit, Element, Event, Font, Length, Padding, Subscription, Task, Theme};
use iced_layershell::to_layer_message;
use rime_core::icons::{Icon, IconFinder};

use crate::background;
use crate::config::Config;
use crate::menu::{ctrl_key, ActionId, ButtonState, Key as MenuKey, Menu, Outcome};
use crate::style::{ButtonStyle, LabelPosition, Look, Style};
use rime_core::instance::{self, Remote};

#[to_layer_message]
#[derive(Debug, Clone)]
pub enum Message {
    /// Tecla pressionada, já traduzida.
    Key(MenuKey),
    /// Ponteiro sobre um botão: seleciona-o.
    Hover(usize),
    /// Clique num botão: ativa-o.
    Click(usize),
    /// Clique fora dos botões: fecha.
    Close,
    /// Clique na área dos botões (entre eles): não fecha.
    Ignore,
    /// Pedido recebido pelo D-Bus (`Toggle` ou `Close`).
    Remote(Remote),
    /// Imagem de fundo desfocada, pronta (`None` se não deu para carregar: fica só a cor).
    Background(Option<image::Handle>),
}

/// Ícone já carregado de uma ação.
#[derive(Debug, Clone)]
enum IconHandle {
    Svg(svg::Handle),
    Raster(image::Handle),
}

pub struct App {
    cfg: Config,
    style: Style,
    font: Font,
    footer_font: Font,
    menu: Menu,
    /// Um por ação, na ordem de `cfg.actions`; `None` se o ícone não foi achado.
    icons: Vec<Option<IconHandle>>,
    /// Imagem de fundo desfocada, se já estiver pronta.
    background: Option<image::Handle>,
}

/// Fonte padrão definida pelo `.conf` (`[window] font`; vazio = a sans-serif do fontconfig).
pub fn base_font(style: &Style) -> Font {
    rime_core::iced_ext::font(style.font_family.as_deref())
}

impl App {
    /// `background` é a imagem já pronta e `pending` o arquivo a decodificar em segundo plano
    /// (ver `background::initial`).
    pub fn new(
        cfg: Config,
        style: Style,
        background: Option<image::Handle>,
        pending: Option<PathBuf>,
    ) -> (Self, Task<Message>) {
        let font = base_font(&style);
        let footer_font = match style.footer.font_family.as_deref() {
            Some(name) => rime_core::iced_ext::font(Some(name)),
            None => font,
        };
        let finder = IconFinder::new();
        let icons = cfg.actions.iter().map(|a| a.icon.as_deref().and_then(|n| load_icon(&finder, n))).collect();
        let menu = Menu::new(cfg.slots(), cfg.selected, style.layout);
        let task = match pending {
            Some(path) => Task::perform(background::load(path, style.background.blur), Message::Background),
            None => Task::none(),
        };
        (Self { cfg, style, font, footer_font, menu, icons, background }, task)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Key(key) => {
                let outcome = self.menu.key(key);
                self.apply(outcome)
            }
            Message::Hover(index) => {
                self.menu.select(index);
                Task::none()
            }
            Message::Click(index) => {
                let outcome = self.menu.activate(index);
                self.apply(outcome)
            }
            Message::Close | Message::Remote(Remote::Toggle | Remote::Close) => iced::exit(),
            Message::Ignore => Task::none(),
            Message::Background(handle) => {
                if handle.is_some() {
                    self.background = handle;
                }
                Task::none()
            }
            // Mensagens de controle da superfície são tratadas pelo iced_layershell.
            _ => Task::none(),
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            event::listen_with(handle_event),
            Subscription::run(instance::remote_events).map(Message::Remote),
        ])
    }

    /// Executa o que o menu decidiu.
    fn apply(&mut self, outcome: Outcome) -> Task<Message> {
        match outcome {
            Outcome::Nothing | Outcome::Armed => Task::none(),
            Outcome::Close => iced::exit(),
            Outcome::Run(id) => self.run(id),
        }
    }

    /// Com `--dry-run`, imprime o comando e sai. Senão, roda-o destacado e sai: o menu não fica
    /// aberto para reaparecer depois (por exemplo, ao voltar da suspensão). Se o processo não
    /// puder ser criado, o menu continua aberto com a mensagem no terminal.
    fn run(&mut self, id: ActionId) -> Task<Message> {
        let command = self.cfg.action(id).command.clone();
        if self.cfg.dry_run {
            println!("{command}");
            let _ = std::io::stdout().flush();
            return iced::exit();
        }
        match spawn_detached(&command) {
            Ok(()) => iced::exit(),
            Err(err) => {
                eprintln!("{}: não consegui rodar `{command}`: {err}", crate::PROGRAM);
                Task::none()
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let st = &self.style;

        let set = self.buttons();
        // Título opcional, em cima dos botões.
        let group: Element<'_, Message> = if st.title.text.is_empty() {
            set
        } else {
            let title = text(st.title.text.as_str())
                .size(st.title.size)
                .font(Font { weight: st.title.weight, ..self.font })
                .color(st.title.color);
            column![title, set].spacing(st.title.spacing).align_x(alignment::Horizontal::Center).into()
        };
        // Painel opcional atrás de tudo (transparente e sem borda por padrão).
        let p = &st.panel;
        let (panel_bg, panel_border, panel_width, panel_radius) = (p.background, p.border, p.border_width, p.radius);
        let panel_shadow = p.shadow.map(Into::into).unwrap_or_default();
        let group = container(group)
            .padding(p.padding)
            .style(move |_: &Theme| container::Style {
                background: Some(panel_bg.into()),
                border: iced::Border { color: panel_border, width: panel_width, radius: panel_radius.into() },
                shadow: panel_shadow,
                ..container::Style::default()
            });

        // Clique entre os botões não fecha (a superfície inteira fecha).
        let (horizontal, vertical) = (st.position.horizontal(), st.position.vertical());
        let m = st.margin;
        let line = container(mouse_area(group).on_press(Message::Ignore))
            .padding(Padding { top: m[0], bottom: m[0], left: m[1], right: m[1] })
            .width(Length::Fill)
            .align_x(horizontal);

        // O conjunto fica acima do rodapé: espaços (que se dividem) de cada lado dele.
        let mut parts: Vec<Element<'_, Message>> = vec![
            Space::new().width(Length::Fill).height(fill_unless(vertical == alignment::Vertical::Top)).into(),
            line.into(),
            Space::new().width(Length::Fill).height(fill_unless(vertical == alignment::Vertical::Bottom)).into(),
        ];
        if st.footer.show {
            let (hint, hint_color) = self.hint();
            let font = Font { weight: st.footer.font_weight, ..self.footer_font };
            let footer = text(hint).size(st.footer.size).color(hint_color).font(font);
            parts.push(
                container(footer)
                    .width(Length::Fill)
                    .align_x(alignment::Horizontal::Center)
                    .padding(Padding { bottom: st.footer.distance, ..Padding::ZERO })
                    .into(),
            );
        }
        let content = column(parts).width(Length::Fill).height(Length::Fill);

        // Fundo: a imagem (se houver) ocupa a tela; por cima, a cor de escurecimento.
        let scrim = st.background.scrim;
        let mut layers = stack![].width(Length::Fill).height(Length::Fill);
        if let Some(handle) = &self.background {
            layers = layers.push(
                image(handle.clone()).content_fit(ContentFit::Cover).width(Length::Fill).height(Length::Fill),
            );
        }
        layers = layers.push(container(Space::new()).width(Length::Fill).height(Length::Fill).style(move |_: &Theme| {
            container::Style { background: Some(scrim.into()), ..container::Style::default() }
        }));
        let screen = layers.push(content);
        mouse_area(screen).on_press(Message::Close).into()
    }

    /// Os botões, na disposição de `[layout]`: uma linha, uma coluna ou uma grade.
    fn buttons(&self) -> Element<'_, Message> {
        let st = &self.style;
        let spacing = st.row_spacing;
        let all: Vec<usize> = (0..self.cfg.actions.len()).collect();
        match st.layout {
            crate::menu::Layout::Row => {
                let buttons: Vec<Element<'_, Message>> = all.iter().map(|&i| self.button(i)).collect();
                row(buttons).spacing(spacing).align_y(alignment::Vertical::Center).into()
            }
            crate::menu::Layout::Column => {
                let buttons: Vec<Element<'_, Message>> = all.iter().map(|&i| self.button(i)).collect();
                column(buttons).spacing(spacing).align_x(alignment::Horizontal::Center).into()
            }
            crate::menu::Layout::Grid { columns } => {
                let rows: Vec<Element<'_, Message>> = all
                    .chunks(columns.max(1))
                    .map(|chunk| {
                        let cells: Vec<Element<'_, Message>> = chunk.iter().map(|&i| self.button(i)).collect();
                        row(cells).spacing(spacing).align_y(alignment::Vertical::Center).into()
                    })
                    .collect();
                column(rows).spacing(spacing).align_x(alignment::Horizontal::Center).into()
            }
        }
    }

    /// Um botão: ícone (se houver) e rótulo, na posição de `label-position`. Com o ponteiro em
    /// cima, ele é selecionado.
    fn button(&self, index: usize) -> Element<'_, Message> {
        let st: &ButtonStyle = &self.style.button;
        let action = &self.cfg.actions[index];
        let state = self.menu.state(index);
        let look: Look = match state {
            ButtonState::Normal => st.normal,
            ButtonState::Selected => st.selected,
            ButtonState::Confirm => st.confirm,
        };
        let label = match state {
            ButtonState::Confirm => self.cfg.confirm_label.as_str(),
            _ => action.label.as_str(),
        };

        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        // Vazio em `icon-color` = a cor do texto.
        let icon_color = look.icon.unwrap_or(look.foreground);
        if let (true, Some(icon)) = (st.show_icon, &self.icons[index]) {
            let size = st.icon_size;
            parts.push(match icon {
                IconHandle::Svg(handle) => svg(handle.clone())
                    .width(size)
                    .height(size)
                    .style(move |_: &Theme, _| svg::Style { color: Some(icon_color) })
                    .into(),
                IconHandle::Raster(handle) => image(handle.clone()).width(size).height(size).into(),
            });
        }
        if st.show_label {
            parts.push(
                text(label.to_string())
                    .size(st.font_size)
                    .font(Font { weight: st.font_weight, ..self.font })
                    .color(look.foreground)
                    .align_x(alignment::Horizontal::Center)
                    .into(),
            );
        }
        // Rótulo acima do ícone: a ordem das partes se inverte.
        if st.label_position == LabelPosition::Above {
            parts.reverse();
        }
        let content: Element<'_, Message> = if st.label_position == LabelPosition::Right {
            row(parts).spacing(st.spacing).align_y(alignment::Vertical::Center).into()
        } else {
            column(parts).spacing(st.spacing).align_x(alignment::Horizontal::Center).into()
        };

        let (background, border, border_width, radius) = (look.background, look.border, st.border_width, st.radius);
        let shadow = st.shadow.map(Into::into).unwrap_or_default();
        let card = container(content)
            .width(Length::Fixed(st.width))
            .height(Length::Fixed(st.height))
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
            .style(move |_: &Theme| container::Style {
                background: Some(background.into()),
                border: iced::Border { color: border, width: border_width, radius: radius.into() },
                shadow,
                ..container::Style::default()
            });
        mouse_area(card).on_enter(Message::Hover(index)).on_press(Message::Click(index)).into()
    }

    /// Linha do rodapé: a dica de teclas ou, na confirmação, o aviso em cor de alerta.
    fn hint(&self) -> (&str, Color) {
        match self.menu.armed() {
            Some(_) => (self.style.footer.confirm_hint.as_str(), self.style.footer.alert),
            None => (self.style.footer.hint.as_str(), self.style.footer.color),
        }
    }
}

/// Espaço de um lado do conjunto: nenhum se o conjunto encosta nesse lado, senão `Fill`.
fn fill_unless(touching: bool) -> Length {
    if touching { Length::Fixed(0.0) } else { Length::Fill }
}

/// Teclas: setas e Tab movem a seleção, Enter e espaço ativam, letras ativam o botão
/// correspondente e Esc fecha. Ctrl+h e Ctrl+l movem a seleção como as setas (estilo vim),
/// com ou sem Shift. Outras combinações com Ctrl, e qualquer combinação com Alt ou Super, são
/// ignoradas.
fn handle_event(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };
    if modifiers.control() {
        let Key::Character(s) = key.as_ref() else {
            return None;
        };
        let mut chars = s.chars();
        return match (chars.next(), chars.next()) {
            (Some(c), None) => ctrl_key(c, modifiers.alt() || modifiers.logo()).map(Message::Key),
            _ => None,
        };
    }
    if modifiers.alt() || modifiers.logo() {
        return None;
    }
    let key = match key.as_ref() {
        Key::Named(Named::Escape) => MenuKey::Escape,
        Key::Named(Named::ArrowLeft) => MenuKey::Left,
        Key::Named(Named::ArrowRight) => MenuKey::Right,
        Key::Named(Named::ArrowUp) => MenuKey::Up,
        Key::Named(Named::ArrowDown) => MenuKey::Down,
        Key::Named(Named::Tab) if modifiers.shift() => MenuKey::BackTab,
        Key::Named(Named::Tab) => MenuKey::Tab,
        Key::Named(Named::Enter) => MenuKey::Enter,
        Key::Named(Named::Space) => MenuKey::Space,
        Key::Character(" ") => MenuKey::Space,
        Key::Character(s) => {
            let mut chars = s.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => MenuKey::Char(c.to_lowercase().next().unwrap_or(c)),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Message::Key(key))
}

/// Carrega o ícone pelo nome freedesktop (tema do usuário, Adwaita, hicolor). Não achado = `None`.
fn load_icon(finder: &IconFinder, name: &str) -> Option<IconHandle> {
    match finder.find_in(name, &["actions", "status", "apps", "applications"])? {
        Icon::Svg(path) => Some(IconHandle::Svg(svg::Handle::from_path(path))),
        Icon::Raster(path) => Some(IconHandle::Raster(image::Handle::from_path(path))),
    }
}

/// Roda `sh -c COMANDO` num grupo de processos próprio e não espera o fim: quem chama pode sair
/// logo em seguida. A saída de erro vai para o terminal de quem iniciou o rime-power.
fn spawn_detached(command: &str) -> std::io::Result<()> {
    let child = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()?;
    // Sem `wait`: o processo segue sozinho e é reparentado quando este sai.
    drop(child);
    Ok(())
}
