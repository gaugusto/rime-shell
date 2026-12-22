//! Interface: uma linha de botões no centro de uma superfície layer-shell de tela cheia, sobre
//! o fundo (a imagem do monitor desfocada, ou a área de trabalho) escurecido. Um clique fora dos
//! botões fecha; Esc fecha.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use iced::keyboard::{self, key::Named, Key};
use iced::widget::{column, container, image, mouse_area, row, stack, svg, text, Space};
use iced::{alignment, event, window, ContentFit, Element, Event, Font, Length, Padding, Subscription, Task, Theme};
use iced_layershell::to_layer_message;
use rime_core::icons::{Icon, IconFinder};

use crate::background;
use crate::config::Config;
use rime_core::instance::{self, Remote};
use crate::menu::{ctrl_key, ActionId, ButtonState, Key as MenuKey, Menu, Outcome};
use crate::style::{ButtonStyle, Look, Style};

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
        let finder = IconFinder::new();
        let icons = cfg.actions.iter().map(|a| a.icon.as_deref().and_then(|n| load_icon(&finder, n))).collect();
        let menu = Menu::new(cfg.slots(), cfg.selected);
        let task = match pending {
            Some(path) => Task::perform(background::load(path, style.background.blur), Message::Background),
            None => Task::none(),
        };
        (Self { cfg, style, font, menu, icons, background }, task)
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

        let buttons: Vec<Element<'_, Message>> =
            (0..self.cfg.actions.len()).map(|i| self.button(i)).collect();
        // Clique entre os botões não fecha (a superfície inteira fecha).
        let line = mouse_area(row(buttons).spacing(st.row_spacing).align_y(alignment::Vertical::Center))
            .on_press(Message::Ignore);

        let (hint, hint_color) = self.hint();
        let footer = text(hint).size(st.footer.size).color(hint_color).font(self.font);

        let content = column![
            Space::new().height(Length::Fill),
            container(line).width(Length::Fill).align_x(alignment::Horizontal::Center),
            Space::new().height(Length::Fill),
            container(footer).width(Length::Fill).align_x(alignment::Horizontal::Center).padding(Padding {
                bottom: 64.0,
                ..Padding::ZERO
            }),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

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

    /// Um botão: ícone (se houver) e rótulo. Com o ponteiro em cima, ele é selecionado.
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

        let mut content = column![].spacing(st.spacing).align_x(alignment::Horizontal::Center);
        if let Some(icon) = &self.icons[index] {
            let size = st.icon_size;
            let element: Element<'_, Message> = match icon {
                IconHandle::Svg(handle) => svg(handle.clone())
                    .width(size)
                    .height(size)
                    .style(move |_: &Theme, _| svg::Style { color: Some(look.foreground) })
                    .into(),
                IconHandle::Raster(handle) => image(handle.clone()).width(size).height(size).into(),
            };
            content = content.push(element);
        }
        content = content.push(
            text(label.to_string())
                .size(st.font_size)
                .font(Font { weight: st.font_weight, ..self.font })
                .color(look.foreground)
                .align_x(alignment::Horizontal::Center),
        );

        let (background, border, radius, border_width) = (look.background, look.border, st.radius, st.border_width);
        let card = container(content)
            .width(Length::Fixed(st.width))
            .height(Length::Fixed(st.height))
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
            .style(move |_: &Theme| container::Style {
                background: Some(background.into()),
                border: iced::Border { color: border, width: border_width, radius: radius.into() },
                ..container::Style::default()
            });
        mouse_area(card).on_enter(Message::Hover(index)).on_press(Message::Click(index)).into()
    }

    /// Linha do rodapé: a dica de teclas ou, na confirmação, o aviso em cor de alerta.
    fn hint(&self) -> (&'static str, iced::Color) {
        match self.menu.armed() {
            Some(_) => ("Pressione de novo para confirmar", self.style.footer_alert),
            None => ("←→/Ctrl+hl ou Tab escolhe · Enter ativa · Esc fecha", self.style.footer.color),
        }
    }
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
