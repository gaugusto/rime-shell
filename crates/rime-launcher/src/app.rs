//! Interface em iced, numa superfície layer-shell que cobre o monitor: a tela fica
//! escurecida ([backdrop]) e o painel do launcher aparece no centro.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iced::keyboard::{self, key::Named, Key};
use iced::mouse;
use iced::widget::{button, column, container, image, mouse_area, operation, row, svg, text, text_input, Space};
use iced::{event, window, Border, Color, Element, Event, Font, Length, Size, Subscription, Task, Theme};
use iced_layershell::to_layer_message;

use crate::config::Config;
use crate::desktop::DesktopEntry;
use rime_core::icons::{Icon, IconFinder};
use crate::search::{Item, Searcher};
use crate::style::{self, Style};

const SEARCH_ID: &str = "rime-launcher-search";

/// Resultado escolhido, lido pelo `main` depois que a janela fecha.
pub static OUTCOME: OnceLock<Outcome> = OnceLock::new();

#[derive(Debug)]
pub enum Outcome {
    Launch(DesktopEntry),
    Print(String),
}

pub enum Source {
    Apps(Vec<DesktopEntry>),
    Lines(Vec<String>),
}

#[to_layer_message]
#[derive(Debug, Clone)]
pub enum Message {
    QueryChanged(String),
    Move(isize),
    Page(isize),
    JumpStart,
    JumpEnd,
    Submit,
    SubmitQuery,
    Activate(usize),
    Cancel,
    /// Clique fora do painel.
    ClickOutside,
    /// Clique no painel (não fecha).
    Ignore,
    /// Quadro da animação de escurecer.
    Frame,
    IconsLoaded(Vec<Option<IconHandle>>),
}

/// Ícone pronto para desenhar. Os raster já vêm decodificados (RGBA): o iced_wgpu carrega
/// `Handle::Rgba` no mesmo quadro, enquanto um handle de caminho vai para um worker e só
/// aparece quadros depois dos SVG.
#[derive(Debug, Clone)]
pub enum IconHandle {
    Svg(svg::Handle),
    Raster(image::Handle),
}

pub struct App {
    cfg: Config,
    source: Source,
    items: Vec<Item>,
    searcher: Searcher,
    query: String,
    filtered: Vec<usize>,
    selected: usize,
    top: usize,
    icons: Vec<Option<IconHandle>>,
    /// Quando abriu (para o escurecimento gradual).
    opened: Instant,
    style: Style,
    font: Font,
}

pub fn window_size(cfg: &Config, style: &Style) -> Size {
    let w = &style.window;
    let list = cfg.lines as f32 * style.row_height(cfg.dmenu);
    let height = w.padding * 2.0 + style.input_height() + w.spacing + list + w.spacing + style.footer_height();
    Size::new(w.width, height)
}

/// Fonte padrão definida pelo tema (`[window] font`; vazio = sans-serif do fontconfig).
pub fn base_font(style: &Style) -> Font {
    rime_core::iced_ext::font(style.window.font_family.as_deref())
}

/// Prepara um ícone: SVG por caminho (o renderizador já o carrega no mesmo quadro); raster
/// decodificado e reduzido a `size`. Arquivo ilegível = sem ícone, como um ícone ausente.
fn load_icon(icon: Icon, size: u32) -> Option<IconHandle> {
    match icon {
        Icon::Svg(p) => Some(IconHandle::Svg(svg::Handle::from_path(p))),
        Icon::Raster(p) => {
            let img = ::image::ImageReader::open(&p).ok()?.with_guessed_format().ok()?.decode().ok()?;
            let img = fit_icon(img.into_rgba8(), size);
            let (w, h) = img.dimensions();
            Some(IconHandle::Raster(image::Handle::from_rgba(w, h, img.into_raw())))
        }
    }
}

/// Reduz a imagem para caber em `size`×`size`, mantendo a proporção. Imagens menores ficam
/// como estão (ampliar não ganha nitidez e o widget já escala).
fn fit_icon(img: ::image::RgbaImage, size: u32) -> ::image::RgbaImage {
    let (w, h) = img.dimensions();
    if w <= size && h <= size {
        return img;
    }
    let scale = size as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).clamp(1, size);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, size);
    ::image::imageops::resize(&img, nw, nh, ::image::imageops::FilterType::CatmullRom)
}

fn to_border(b: style::Border, radius: f32) -> Border {
    Border { color: b.color, width: b.width, radius: radius.into() }
}

impl App {
    pub fn new(
        cfg: Config,
        style: Style,
        source: Source,
        usage: &std::collections::HashMap<String, u32>,
    ) -> (Self, Task<Message>) {
        let items: Vec<Item> = match &source {
            Source::Apps(entries) => entries
                .iter()
                .map(|e| Item {
                    primary: e.name.clone(),
                    extra: e.search_extra(),
                    boost: usage.get(&e.id).map_or(0, |n| n.min(&20) * 4),
                })
                .collect(),
            Source::Lines(lines) => lines
                .iter()
                .map(|l| Item { primary: l.clone(), extra: String::new(), boost: 0 })
                .collect(),
        };

        // Sem busca, os apps mais usados aparecem primeiro.
        let mut filtered: Vec<usize> = (0..items.len()).collect();
        if let Source::Apps(_) = source {
            filtered.sort_by(|a, b| items[*b].boost.cmp(&items[*a].boost));
        }

        let mut tasks = vec![operation::focus(SEARCH_ID)];
        if let (true, Source::Apps(entries)) = (cfg.icons, &source) {
            let names: Vec<Option<String>> = entries.iter().map(|e| e.icon.clone()).collect();
            // Tamanho desenhado, em pixels inteiros (a escala do usuário é 1).
            let size = (style.icon_size.ceil() as u32).max(1);
            // O executor tokio do iced roda o futuro numa thread do runtime, fora da interface.
            tasks.push(Task::perform(
                async move {
                    let finder = IconFinder::new();
                    names
                        .into_iter()
                        .map(|n| n.and_then(|n| finder.find(&n)).and_then(|i| load_icon(i, size)))
                        .collect()
                },
                Message::IconsLoaded,
            ));
        }

        let app = Self {
            searcher: Searcher::new(cfg.ignore_case),
            icons: Vec::new(),
            cfg,
            source,
            items,
            query: String::new(),
            filtered,
            selected: 0,
            top: 0,
            opened: Instant::now(),
            font: base_font(&style),
            style,
        };
        (app, Task::batch(tasks))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::QueryChanged(query) => {
                self.query = query;
                self.refilter();
            }
            Message::Move(delta) => self.move_selection(delta, true),
            Message::Page(dir) => self.move_selection(dir * self.cfg.lines as isize, false),
            Message::JumpStart => self.set_selected(0),
            Message::JumpEnd => self.set_selected(self.filtered.len().saturating_sub(1)),
            Message::Submit => return self.activate(self.selected),
            Message::Activate(pos) => return self.activate(pos),
            Message::SubmitQuery => {
                if self.accepts_free_text() {
                    let _ = OUTCOME.set(Outcome::Print(self.query.clone()));
                    return iced::exit();
                }
            }
            Message::Cancel => return iced::exit(),
            Message::ClickOutside => {
                if !self.cfg.keep_open {
                    return iced::exit();
                }
            }
            Message::Ignore | Message::Frame => {}
            Message::IconsLoaded(icons) => self.icons = icons,
            // Mensagens de controle da superfície são tratadas pelo iced_layershell.
            _ => {}
        }
        Task::none()
    }

    fn refilter(&mut self) {
        self.filtered = if self.query.trim().is_empty() && matches!(self.source, Source::Apps(_)) {
            let mut all: Vec<usize> = (0..self.items.len()).collect();
            all.sort_by(|a, b| self.items[*b].boost.cmp(&self.items[*a].boost));
            all
        } else {
            self.searcher.filter(&self.items, &self.query)
        };
        self.selected = 0;
        self.top = 0;
    }

    fn move_selection(&mut self, delta: isize, wrap: bool) {
        let len = self.filtered.len() as isize;
        if len == 0 {
            return;
        }
        let mut next = self.selected as isize + delta;
        if wrap {
            next = next.rem_euclid(len);
        } else {
            next = next.clamp(0, len - 1);
        }
        self.set_selected(next as usize);
    }

    fn set_selected(&mut self, index: usize) {
        self.selected = index;
        let lines = self.cfg.lines;
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + lines {
            self.top = self.selected + 1 - lines;
        }
    }

    /// No dmenu, o texto digitado pode ser devolvido no lugar de uma opção, exceto com
    /// `--only-match` ou `--index` (quem pede o índice espera sempre um número).
    fn accepts_free_text(&self) -> bool {
        self.cfg.dmenu && !self.cfg.only_match && !self.cfg.print_index && !self.query.is_empty()
    }

    fn activate(&mut self, pos: usize) -> Task<Message> {
        let Some(&index) = self.filtered.get(pos) else {
            // Sem resultado: no dmenu, devolve o texto digitado (como o dmenu clássico).
            if self.accepts_free_text() {
                let _ = OUTCOME.set(Outcome::Print(self.query.clone()));
                return iced::exit();
            }
            return Task::none();
        };
        let outcome = match &self.source {
            Source::Apps(entries) => Outcome::Launch(entries[index].clone()),
            Source::Lines(_) if self.cfg.print_index => Outcome::Print(index.to_string()),
            Source::Lines(lines) => Outcome::Print(lines[index].clone()),
        };
        let _ = OUTCOME.set(outcome);
        iced::exit()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let keys = event::listen_with(handle_event);
        if self.fade_progress() < 1.0 {
            Subscription::batch([keys, iced::time::every(Duration::from_millis(16)).map(|_| Message::Frame)])
        } else {
            keys
        }
    }

    /// De 0 a 1: quanto do escurecimento já apareceu.
    fn fade_progress(&self) -> f32 {
        let fade = self.style.backdrop.fade;
        if fade.is_zero() || !self.cfg.dim {
            return 1.0;
        }
        (self.opened.elapsed().as_secs_f32() / fade.as_secs_f32()).min(1.0)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let st = &self.style;
        let placeholder = self
            .cfg
            .prompt
            .clone()
            .unwrap_or_else(|| if self.cfg.dmenu { "Buscar…".into() } else { "Abrir aplicativo…".into() });

        let input_style = st.input;
        let input = text_input(&placeholder, &self.query)
            .id(SEARCH_ID)
            .on_input(Message::QueryChanged)
            .padding([input_style.padding[0], input_style.padding[1]])
            .size(input_style.font_size)
            .style(move |_theme: &Theme, status| {
                let focused = matches!(status, text_input::Status::Focused { .. });
                let mut border = to_border(input_style.border, input_style.radius);
                if focused
                    && let Some(c) = input_style.focus_border {
                        border.color = c;
                    }
                text_input::Style {
                    background: input_style.background.into(),
                    border,
                    icon: input_style.placeholder,
                    placeholder: input_style.placeholder,
                    value: input_style.color,
                    selection: input_style.selection,
                }
            });

        let row_h = st.row_height(self.cfg.dmenu);
        let end = (self.top + self.cfg.lines).min(self.filtered.len());
        let mut list = column![].spacing(0);
        for pos in self.top..end {
            list = list.push(self.view_row(pos, row_h));
        }
        let footer_color = st.footer_color;
        let list: Element<_> = if self.filtered.is_empty() {
            container(text("Nenhum resultado").size(st.footer_size + 2.0).color(footer_color))
                .center_x(Length::Fill)
                .padding(12)
                .into()
        } else {
            list.into()
        };

        let footer = row![
            text(if self.cfg.dmenu {
                "Enter escolhe · Shift+Enter usa o texto · Esc cancela"
            } else {
                "Enter abre · ↑↓ navega · Esc fecha"
            })
            .size(st.footer_size)
            .color(footer_color),
            Space::new().width(Length::Fill),
            // Posição do item selecionado / quantidade de resultados.
            text(if self.filtered.is_empty() {
                "0/0".to_string()
            } else {
                format!("{}/{}", self.selected + 1, self.filtered.len())
            })
                .size(st.footer_size)
                .color(footer_color),
        ]
        .height(st.footer_height());

        let content = column![
            input,
            container(list).height(Length::Fixed(self.cfg.lines as f32 * row_h)),
            footer,
        ]
        .spacing(st.window.spacing);

        let win = st.window.clone();
        let size = window_size(&self.cfg, st);
        let panel = container(content)
            .padding(win.padding)
            .width(size.width)
            .height(size.height)
            .style(move |_theme: &Theme| container::Style {
                background: Some(win.background.into()),
                border: to_border(win.border, win.radius),
                ..container::Style::default()
            });

        let backdrop = if self.cfg.dim {
            let c = st.backdrop.color;
            Color { a: c.a * self.fade_progress(), ..c }
        } else {
            Color::TRANSPARENT
        };
        let screen = container(mouse_area(panel).on_press(Message::Ignore))
            .center(Length::Fill)
            .style(move |_theme: &Theme| container::Style {
                background: Some(backdrop.into()),
                ..container::Style::default()
            });
        mouse_area(screen).on_press(Message::ClickOutside).into()
    }

    fn view_row(&self, pos: usize, row_h: f32) -> Element<'_, Message> {
        let st = &self.style;
        let index = self.filtered[pos];
        let selected = pos == self.selected;
        let title_style = st.title;
        let subtitle_style = st.subtitle;
        // `None` herda a cor da linha (definida no estilo do botão).
        let title_color = if selected { title_style.selected_color.or(title_style.color) } else { title_style.color };
        let subtitle_color =
            if selected { subtitle_style.selected_color.or(subtitle_style.color) } else { subtitle_style.color };
        let title_font = Font { weight: title_style.weight, ..self.font };
        let subtitle_font = Font { weight: subtitle_style.weight, ..self.font };

        let content: Element<_> = match &self.source {
            Source::Lines(lines) => text(lines[index].as_str())
                .size(title_style.font_size)
                .font(title_font)
                .color_maybe(title_color)
                .wrapping(text::Wrapping::None)
                .into(),
            Source::Apps(entries) => {
                let entry = &entries[index];
                let size = st.icon_size;
                let icon: Element<_> = match self.icons.get(index).and_then(|i| i.as_ref()) {
                    Some(IconHandle::Svg(h)) => svg(h.clone()).width(size).height(size).into(),
                    Some(IconHandle::Raster(h)) => image(h.clone()).width(size).height(size).into(),
                    None => Space::new().width(size).height(size).into(),
                };
                let subtitle = entry.comment.as_deref().or(entry.generic_name.as_deref()).unwrap_or("");
                let mut labels = column![text(entry.name.as_str())
                    .size(title_style.font_size)
                    .font(title_font)
                    .color_maybe(title_color)
                    .wrapping(text::Wrapping::None)];
                if !subtitle.is_empty() {
                    labels = labels.push(
                        text(subtitle)
                            .size(subtitle_style.font_size)
                            .font(subtitle_font)
                            .color_maybe(subtitle_color)
                            .wrapping(text::Wrapping::None),
                    );
                }
                row![icon, labels].spacing(12).align_y(iced::Alignment::Center).into()
            }
        };

        let row_style = st.row;
        button(container(content).center_y(Length::Fill).clip(true))
            .on_press(Message::Activate(pos))
            .width(Length::Fill)
            .height(Length::Fixed(row_h))
            .padding([row_style.padding[0], row_style.padding[1]])
            .style(move |_theme: &Theme, status| {
                let base = row_style.normal;
                let state = if selected {
                    Some(row_style.selected)
                } else if status == button::Status::Hovered {
                    Some(row_style.hover)
                } else {
                    None
                };
                let pick = |f: fn(&style::RowState) -> Option<Color>| state.as_ref().and_then(f).or(f(&base));
                let border = state.and_then(|s| s.border).or(base.border);
                button::Style {
                    background: pick(|s| s.background).map(Into::into),
                    text_color: pick(|s| s.color).unwrap_or(Color::WHITE),
                    border: border.map_or(
                        Border { radius: row_style.radius.into(), ..Border::default() },
                        |b| to_border(b, row_style.radius),
                    ),
                    ..button::Style::default()
                }
            })
            .into()
    }
}

fn handle_event(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            let ctrl = modifiers.control();
            let shift = modifiers.shift();
            match key.as_ref() {
                Key::Named(Named::Escape) => Some(Message::Cancel),
                Key::Named(Named::Enter) if shift => Some(Message::SubmitQuery),
                Key::Named(Named::Enter) => Some(Message::Submit),
                Key::Named(Named::ArrowDown) => Some(Message::Move(1)),
                Key::Named(Named::ArrowUp) => Some(Message::Move(-1)),
                Key::Named(Named::Tab) if shift => Some(Message::Move(-1)),
                Key::Named(Named::Tab) => Some(Message::Move(1)),
                Key::Named(Named::PageDown) => Some(Message::Page(1)),
                Key::Named(Named::PageUp) => Some(Message::Page(-1)),
                Key::Named(Named::Home) if ctrl => Some(Message::JumpStart),
                Key::Named(Named::End) if ctrl => Some(Message::JumpEnd),
                Key::Character(c) if ctrl => match c {
                    "n" | "j" => Some(Message::Move(1)),
                    "p" | "k" => Some(Message::Move(-1)),
                    "g" | "[" => Some(Message::Cancel),
                    _ => None,
                },
                _ => None,
            }
        }
        Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
            let y = match delta {
                mouse::ScrollDelta::Lines { y, .. } => y,
                mouse::ScrollDelta::Pixels { y, .. } => y / 20.0,
            };
            if y > 0.0 {
                Some(Message::Move(-1))
            } else if y < 0.0 {
                Some(Message::Move(1))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::fit_icon;
    use ::image::RgbaImage;

    #[test]
    fn reduz_icone_grande() {
        assert_eq!(fit_icon(RgbaImage::new(256, 256), 48).dimensions(), (48, 48));
    }

    #[test]
    fn mantem_icone_pequeno() {
        assert_eq!(fit_icon(RgbaImage::new(16, 16), 48).dimensions(), (16, 16));
    }

    #[test]
    fn mantem_proporcao() {
        assert_eq!(fit_icon(RgbaImage::new(200, 100), 48).dimensions(), (48, 24));
        assert_eq!(fit_icon(RgbaImage::new(1000, 1), 48).dimensions(), (48, 1));
    }
}
