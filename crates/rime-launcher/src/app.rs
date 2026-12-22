//! Interface em iced, numa superfície layer-shell que cobre o monitor: a tela fica
//! escurecida ([backdrop]) e o painel do launcher aparece na posição de `[window] position`.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iced::keyboard::{self, key::Named, Key};
use iced::mouse;
use iced::widget::{button, column, container, image, mouse_area, operation, row, svg, text, text_input, Space, Text};
use iced::alignment::Horizontal;
use iced::{alignment, event, window, Border, Color, Element, Event, Font, Length, Padding, Subscription, Task, Theme};
use iced_layershell::to_layer_message;

use crate::config::Config;
use crate::desktop::DesktopEntry;
use crate::search::{Item, Searcher};
use crate::style::{self, Style, Width};
use rime_core::icons::{Icon, IconFinder};
use rime_core::value::Placement;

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
    /// Anda `n` itens, dando a volta nas pontas (Tab, roda do mouse).
    Move(isize),
    /// Anda uma linha da grade para cima (-1) ou para baixo (1); na lista, um item.
    Vertical(isize),
    /// Para os lados, só na grade e com o campo vazio (com texto, as setas editam o campo).
    Step(isize),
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
    /// Primeira linha visível (uma linha tem `list.columns` itens).
    top: usize,
    icons: Vec<Option<IconHandle>>,
    /// Lupa do campo de busca, se `[input] show-icon`.
    search_icon: Option<IconHandle>,
    /// Quando abriu (para o escurecimento gradual).
    opened: Instant,
    style: Style,
    font: Font,
    input_font: Font,
    footer_font: Font,
}

/// Altura do painel: padding, campo, lista (com o espaçamento entre linhas) e rodapé, com o
/// espaçamento entre cada parte.
pub fn panel_height(cfg: &Config, style: &Style) -> f32 {
    let lines = cfg.lines as f32;
    let row_h = style.row_height(cfg.dmenu);
    let list = lines * row_h + (lines - 1.0).max(0.0) * style.list.spacing;
    let mut inner = style.input_height() + style.window.spacing + list;
    if style.footer.show {
        inner += style.window.spacing + style.footer_height();
    }
    inner + style.window.padding.vertical()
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

fn to_border(b: style::Border, radius: rime_core::value::Corners) -> Border {
    Border { color: b.color, width: b.width, radius: radius.into() }
}

/// Próxima posição ao subir (`down = false`) ou descer uma linha da grade, com a volta: quem
/// desce da última linha cai na primeira, na mesma coluna; quem sobe da primeira vai à última
/// linha que tem a coluna. Com `cols` = 1 é a lista, que dá a volta nas pontas.
pub fn vertical_step(selected: usize, len: usize, cols: usize, down: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let cols = cols.max(1);
    if down {
        if selected + cols < len { selected + cols } else { selected % cols }
    } else if selected >= cols {
        selected - cols
    } else {
        let target = ((len - 1) / cols) * cols + selected % cols;
        if target < len { target } else { target - cols }
    }
}

/// Posição do painel dentro da tela. Com largura em porcentagem, as partes laterais são
/// `FillPortion`, então o painel ocupa a fração certa da tela.
fn place<'a>(panel: Element<'a, Message>, width: Width, pos: Placement, margin: [f32; 2]) -> Element<'a, Message> {
    let (h, v) = (pos.horizontal(), pos.vertical());
    let fill_unless = |zero: bool| if zero { Length::Fixed(0.0) } else { Length::Fill };
    let (left, right) = match width {
        Width::Px(_) => (fill_unless(h == Horizontal::Left), fill_unless(h == Horizontal::Right)),
        Width::Percent(p) => {
            let free = 100 - p;
            let left = match h {
                Horizontal::Left => 0,
                Horizontal::Right => free,
                _ => free / 2,
            };
            let portion = |n: u16| if n == 0 { Length::Fixed(0.0) } else { Length::FillPortion(n) };
            (portion(left), portion(free - left))
        }
    };
    let row_line = row![Space::new().width(left), panel, Space::new().width(right)].width(Length::Fill);
    // Sem espaço de um lado quando o painel encosta nele; o outro lado ocupa o resto.
    let top = fill_unless(v == alignment::Vertical::Top);
    let bottom = fill_unless(v == alignment::Vertical::Bottom);
    let col = column![
        Space::new().width(Length::Fill).height(top),
        row_line,
        Space::new().width(Length::Fill).height(bottom),
    ]
    .width(Length::Fill)
    .height(Length::Fill);
    container(col)
        .padding(Padding { top: margin[0], bottom: margin[0], left: margin[1], right: margin[1] })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Largura de um elemento de linha: ocupa a linha inteira só quando a disposição pede (grade,
/// texto centralizado ou à direita, ícone à direita). Nos outros casos fica com a largura do
/// conteúdo, como antes: a posição dos glifos não muda.
fn fill_if(needed: bool) -> Length {
    if needed { Length::Fill } else { Length::Shrink }
}

/// Texto de um rótulo (nome, subtítulo ou mensagem), com a fonte e a cor do estado.
fn label(s: &str, size: f32, font: Font, color: Option<Color>, width: Length, align: Horizontal) -> Text<'_> {
    text(s).size(size).font(font).color_maybe(color).wrapping(text::Wrapping::None).width(width).align_x(align)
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

        let font = base_font(&style);
        let input_font = match style.input.font_family.as_deref() {
            Some(name) => rime_core::iced_ext::font(Some(name)),
            None => font,
        };
        let footer_font = match style.footer.font_family.as_deref() {
            Some(name) => rime_core::iced_ext::font(Some(name)),
            None => font,
        };

        let finder = IconFinder::new();
        let icon_size = (style.icon.size.ceil() as u32).max(1);
        let search_icon = style.input.icon.as_ref().and_then(|i| {
            let icon = finder.find_in(&i.name, &["actions", "status", "apps", "applications"])?;
            load_icon(icon, i.size.ceil() as u32)
        });

        let mut tasks = vec![operation::focus(SEARCH_ID)];
        if let (true, Source::Apps(entries)) = (cfg.icons && style.icon.show, &source) {
            let names: Vec<Option<String>> = entries.iter().map(|e| e.icon.clone()).collect();
            // O executor tokio do iced roda o futuro numa thread do runtime, fora da interface.
            tasks.push(Task::perform(
                async move {
                    let finder = IconFinder::new();
                    names
                        .into_iter()
                        .map(|n| n.and_then(|n| finder.find(&n)).and_then(|i| load_icon(i, icon_size)))
                        .collect()
                },
                Message::IconsLoaded,
            ));
        }

        let app = Self {
            searcher: Searcher::new(cfg.ignore_case),
            icons: Vec::new(),
            search_icon,
            cfg,
            source,
            items,
            query: String::new(),
            filtered,
            selected: 0,
            top: 0,
            opened: Instant::now(),
            font,
            input_font,
            footer_font,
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
            Message::Vertical(dir) => {
                if !self.filtered.is_empty() {
                    let cols = self.style.list.columns;
                    let next = vertical_step(self.selected, self.filtered.len(), cols, dir > 0);
                    self.set_selected(next);
                }
            }
            Message::Step(delta) => {
                if self.style.list.columns > 1 && self.query.is_empty() {
                    self.move_selection(delta, true);
                }
            }
            Message::Page(dir) => self.move_selection(dir * self.page_items() as isize, false),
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

    /// Itens que cabem na lista visível (uma página).
    fn page_items(&self) -> usize {
        self.cfg.lines * self.style.list.columns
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

    /// Seleciona um item e rola a lista para que a linha dele apareça.
    fn set_selected(&mut self, index: usize) {
        self.selected = index;
        let row = index / self.style.list.columns;
        let lines = self.cfg.lines;
        if row < self.top {
            self.top = row;
        } else if row >= self.top + lines {
            self.top = row + 1 - lines;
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
        let dmenu = self.cfg.dmenu;
        let cols = st.list.columns;
        let row_h = st.row_height(dmenu);
        let spacing = st.list.spacing;

        let list: Element<_> = if self.filtered.is_empty() {
            container(text(st.empty.text.as_str()).size(st.empty.font_size).color(st.empty.color))
                .center_x(Length::Fill)
                .padding(st.empty.padding)
                .into()
        } else {
            let total_rows = self.filtered.len().div_ceil(cols);
            let end = (self.top + self.cfg.lines).min(total_rows);
            let mut list = column![].spacing(spacing);
            for r in self.top..end {
                let first = r * cols;
                let last = (first + cols).min(self.filtered.len());
                if cols == 1 {
                    list = list.push(self.view_row(first, row_h));
                } else {
                    // Linha da grade: as células vazias do fim ocupam o espaço, para que as
                    // células continuem com a mesma largura.
                    let mut cells: Vec<Element<_>> = (first..last).map(|pos| self.view_row(pos, row_h)).collect();
                    while cells.len() < cols {
                        cells.push(Space::new().width(Length::Fill).into());
                    }
                    list = list.push(row(cells).spacing(spacing));
                }
            }
            list.into()
        };
        let lines = self.cfg.lines as f32;
        let list_h = lines * row_h + (lines - 1.0).max(0.0) * spacing;

        let input = self.view_input();
        let list = container(list).height(Length::Fixed(list_h));
        let mut items: Vec<Element<_>> = if st.input.bottom {
            vec![list.into(), input]
        } else {
            vec![input, list.into()]
        };
        if st.footer.show {
            items.push(self.view_footer());
        }
        let content = column(items).spacing(st.window.spacing);

        let win = st.window.clone();
        let width = match win.width {
            Width::Px(w) => Length::Fixed(w),
            Width::Percent(p) => Length::FillPortion(p),
        };
        let border = to_border(win.border, win.radius);
        let shadow = win.shadow.map(Into::into).unwrap_or_default();
        let background = win.background;
        let panel = container(content)
            .padding(win.padding)
            .width(width)
            .height(Length::Fixed(panel_height(&self.cfg, st)))
            .style(move |_theme: &Theme| container::Style {
                background: Some(background.into()),
                border,
                shadow,
                ..container::Style::default()
            });

        let placed = place(mouse_area(panel).on_press(Message::Ignore).into(), win.width, win.position, win.margin);

        let backdrop = if self.cfg.dim {
            let c = st.backdrop.color;
            Color { a: c.a * self.fade_progress(), ..c }
        } else {
            Color::TRANSPARENT
        };
        let screen = container(placed).width(Length::Fill).height(Length::Fill).style(move |_theme: &Theme| {
            container::Style { background: Some(backdrop.into()), ..container::Style::default() }
        });
        mouse_area(screen).on_press(Message::ClickOutside).into()
    }

    /// Campo de busca: o texto, e a lupa à esquerda se `[input] show-icon`.
    fn view_input(&self) -> Element<'_, Message> {
        let st = &self.style.input;
        let placeholder = self.cfg.prompt.clone().unwrap_or_else(|| {
            if self.cfg.dmenu { st.dmenu_placeholder_text.clone() } else { st.placeholder_text.clone() }
        });
        let with_icon = st.icon.is_some();
        // Com lupa, o campo fica sem caixa (ela vai no contêiner), e o texto vai no meio dela.
        let padding = if with_icon { Padding::ZERO } else { st.padding.into() };
        let (background, color, placeholder_color, selection) = (st.background, st.color, st.placeholder, st.selection);
        let (border, radius, focus_border) = (st.border, st.radius, st.focus_border);

        let field = text_input(&placeholder, &self.query)
            .id(SEARCH_ID)
            .on_input(Message::QueryChanged)
            .padding(padding)
            .size(st.font_size)
            .font(Font { weight: st.font_weight, ..self.input_font })
            .width(Length::Fill)
            .style(move |_theme: &Theme, status| {
                let focused = matches!(status, text_input::Status::Focused { .. });
                if with_icon {
                    return text_input::Style {
                        background: Color::TRANSPARENT.into(),
                        border: Border::default(),
                        icon: placeholder_color,
                        placeholder: placeholder_color,
                        value: color,
                        selection,
                    };
                }
                let mut border = to_border(border, radius);
                if focused && let Some(c) = focus_border {
                    border.color = c;
                }
                text_input::Style {
                    background: background.into(),
                    border,
                    icon: placeholder_color,
                    placeholder: placeholder_color,
                    value: color,
                    selection,
                }
            });

        let Some(icon) = &st.icon else {
            return field.into();
        };
        let mut line: Vec<Element<_>> = Vec::new();
        if let Some(handle) = &self.search_icon {
            let size = icon.size;
            line.push(match handle {
                IconHandle::Svg(h) => svg(h.clone())
                    .width(size)
                    .height(size)
                    .style(move |_: &Theme, _| svg::Style { color: Some(placeholder_color) })
                    .into(),
                IconHandle::Raster(h) => image(h.clone()).width(size).height(size).into(),
            });
        }
        line.push(field.into());
        let border_color = focus_border.unwrap_or(border.color);
        container(row(line).spacing(icon.spacing).align_y(alignment::Vertical::Center))
            .padding(st.padding)
            .width(Length::Fill)
            .style(move |_theme: &Theme| container::Style {
                background: Some(background.into()),
                border: Border { color: border_color, width: border.width, radius: radius.into() },
                ..container::Style::default()
            })
            .into()
    }

    /// Rodapé: a dica de teclas e, se `counter`, a posição do item selecionado e o total.
    fn view_footer(&self) -> Element<'_, Message> {
        let st = &self.style.footer;
        let font = Font { weight: st.font_weight, ..self.footer_font };
        let hint = if self.cfg.dmenu { st.dmenu_hint.as_str() } else { st.hint.as_str() };
        let mut parts: Vec<Element<_>> = vec![text(hint).size(st.font_size).font(font).color(st.color).into()];
        if st.counter {
            let count = if self.filtered.is_empty() {
                "0/0".to_string()
            } else {
                format!("{}/{}", self.selected + 1, self.filtered.len())
            };
            parts.push(Space::new().width(Length::Fill).into());
            parts.push(text(count).size(st.font_size).font(font).color(st.color).into());
        }
        row(parts).height(self.style.footer_height()).into()
    }

    /// Uma célula: na lista, uma linha (ícone à esquerda ou à direita, nome e subtítulo); na
    /// grade, o ícone em cima e o nome embaixo.
    fn view_row(&self, pos: usize, height: f32) -> Element<'_, Message> {
        let st = &self.style;
        let index = self.filtered[pos];
        let selected = pos == self.selected;
        let grid = st.list.columns > 1;
        // A linha ocupa a largura toda quando o alinhamento ou o ícone à direita pedem.
        let fill = st.title.align != Horizontal::Left || st.icon.right;
        let title = st.title;
        let subtitle = st.subtitle;
        // `None` herda a cor da linha (definida no estilo do botão).
        let title_color = if selected { title.selected_color.or(title.color) } else { title.color };
        let subtitle_color = if selected { subtitle.text.selected_color.or(subtitle.text.color) } else { subtitle.text.color };
        let title_font = Font { weight: title.weight, ..self.font };
        let subtitle_font = Font { weight: subtitle.text.weight, ..self.font };

        let content: Element<_> = match &self.source {
            Source::Lines(lines) => {
                // Na grade, o texto fica centralizado (como os nomes da grade do modo app).
                let align = if grid { Horizontal::Center } else { title.align };
                let text = label(lines[index].as_str(), title.font_size, title_font, title_color, fill_if(align != Horizontal::Left || grid), align);
                if grid { text.wrapping(text::Wrapping::Word).into() } else { text.into() }
            }
            Source::Apps(entries) => {
                let entry = &entries[index];
                let icon = self.icon_element(index);
                if grid {
                    let mut col = column![].align_x(alignment::Horizontal::Center).spacing(st.icon.spacing);
                    if let Some(icon) = icon {
                        col = col.push(icon);
                    }
                    col = col.push(
                        label(entry.name.as_str(), title.font_size, title_font, title_color, Length::Fill, Horizontal::Center)
                            .wrapping(text::Wrapping::Word),
                    );
                    col.width(Length::Fill).into()
                } else {
                    let sub = entry.comment.as_deref().or(entry.generic_name.as_deref()).unwrap_or("");
                    let name = label(entry.name.as_str(), title.font_size, title_font, title_color, fill_if(fill), title.align);
                    let labels: Element<_> = if sub.is_empty() || !subtitle.show {
                        name.into()
                    } else if subtitle.right {
                        let name = label(entry.name.as_str(), title.font_size, title_font, title_color, Length::Shrink, title.align);
                        let sub = label(sub, subtitle.text.font_size, subtitle_font, subtitle_color, Length::Shrink, subtitle.text.align);
                        container(row![name, sub].spacing(subtitle.spacing).align_y(alignment::Vertical::Center))
                            .width(Length::Fill)
                            .align_x(title.align)
                            .into()
                    } else {
                        let sub = label(sub, subtitle.text.font_size, subtitle_font, subtitle_color, fill_if(fill), subtitle.text.align);
                        column![name, sub].width(fill_if(fill)).into()
                    };
                    let mut parts: Vec<Element<_>> = Vec::new();
                    match icon {
                        Some(icon) if st.icon.right => {
                            parts.push(labels);
                            parts.push(icon);
                        }
                        Some(icon) => {
                            parts.push(icon);
                            parts.push(labels);
                        }
                        None => parts.push(labels),
                    }
                    row(parts).spacing(st.icon.spacing).width(fill_if(fill)).align_y(alignment::Vertical::Center).into()
                }
            }
        };

        let row_style = st.row;
        let cell = button(container(content).center_y(Length::Fill).width(fill_if(grid || fill)).clip(true))
            .on_press(Message::Activate(pos))
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .padding(row_style.padding)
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
                let radius = state.and_then(|s| s.radius).unwrap_or(row_style.radius);
                button::Style {
                    background: pick(|s| s.background).map(Into::into),
                    text_color: pick(|s| s.color).unwrap_or(Color::WHITE),
                    border: border.map_or(Border { radius: radius.into(), ..Border::default() }, |b| to_border(b, radius)),
                    ..button::Style::default()
                }
            });

        if row_style.accent_width <= 0.0 {
            return cell.into();
        }
        // Faixa ao lado da linha: só na selecionada, mas as outras guardam o espaço.
        let width = row_style.accent_width;
        let accent: Element<_> = if selected {
            let c = row_style.accent_color;
            container(Space::new())
                .width(width)
                .height(Length::Fill)
                .style(move |_theme: &Theme| container::Style { background: Some(c.into()), ..container::Style::default() })
                .into()
        } else {
            Space::new().width(width).height(Length::Fill).into()
        };
        row![accent, cell].width(Length::Fill).height(Length::Fixed(height)).into()
    }

    /// Ícone do item (ou um espaço do mesmo tamanho, se ainda não carregou); `None` se
    /// `[icon] show = false`.
    fn icon_element(&self, index: usize) -> Option<Element<'_, Message>> {
        if !self.style.icon.show {
            return None;
        }
        let size = self.style.icon.size;
        Some(match self.icons.get(index).and_then(|i| i.as_ref()) {
            Some(IconHandle::Svg(h)) => svg(h.clone()).width(size).height(size).into(),
            Some(IconHandle::Raster(h)) => image(h.clone()).width(size).height(size).into(),
            None => Space::new().width(size).height(size).into(),
        })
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
                Key::Named(Named::ArrowDown) => Some(Message::Vertical(1)),
                Key::Named(Named::ArrowUp) => Some(Message::Vertical(-1)),
                Key::Named(Named::ArrowLeft) => Some(Message::Step(-1)),
                Key::Named(Named::ArrowRight) => Some(Message::Step(1)),
                Key::Named(Named::Tab) if shift => Some(Message::Move(-1)),
                Key::Named(Named::Tab) => Some(Message::Move(1)),
                Key::Named(Named::PageDown) => Some(Message::Page(1)),
                Key::Named(Named::PageUp) => Some(Message::Page(-1)),
                Key::Named(Named::Home) if ctrl => Some(Message::JumpStart),
                Key::Named(Named::End) if ctrl => Some(Message::JumpEnd),
                Key::Character(c) if ctrl => match c {
                    "n" | "j" => Some(Message::Vertical(1)),
                    "p" | "k" => Some(Message::Vertical(-1)),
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
    use super::{fit_icon, panel_height, vertical_step};
    use crate::config::Config;
    use crate::style::Style;
    use ::image::RgbaImage;
    use rime_core::{Conf, Diagnostics, Palette};

    fn style_from(user: &str) -> Style {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(rime_core::colors::DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse(user, "user", &mut d));
        Style::from_conf(&conf, &palette, &mut d)
    }

    fn cfg(lines: usize, dmenu: bool) -> Config {
        Config {
            dmenu,
            prompt: None,
            lines,
            ignore_case: false,
            print_index: false,
            only_match: false,
            keep_open: false,
            dim: true,
            icons: true,
        }
    }

    #[test]
    fn altura_do_painel_padrao() {
        // Padding 12 × 2, campo 45,4, espaço 8, lista 8 × 48, espaço 8, rodapé 12 × 1,3.
        let h = panel_height(&cfg(8, false), &style_from(""));
        assert!((h - 485.0).abs() < 1e-3, "{h}");
    }

    #[test]
    fn altura_com_rodape_escondido_e_espacos() {
        let h = panel_height(&cfg(8, false), &style_from("[footer]\nshow = false\n"));
        assert!((h - (485.0 - 8.0 - 15.6)).abs() < 1e-3, "{h}");
        // Espaço entre as linhas da lista: 7 espaços entre 8 linhas.
        let h = panel_height(&cfg(8, false), &style_from("[list]\nspacing = 4\n"));
        assert!((h - (485.0 + 7.0 * 4.0)).abs() < 1e-3, "{h}");
    }

    #[test]
    fn altura_da_grade_e_do_dmenu() {
        // Grade: as linhas são células de 100; sem espaço entre elas, 2 linhas.
        let h = panel_height(&cfg(2, false), &style_from("[list]\ncolumns = 3\ncell-height = 100\n"));
        assert!((h - (24.0 + 45.4 + 8.0 + 200.0 + 8.0 + 15.6)).abs() < 1e-3, "{h}");
        // Dmenu usa a altura de linha do dmenu (30).
        let h = panel_height(&cfg(4, true), &style_from(""));
        assert!((h - (24.0 + 45.4 + 8.0 + 120.0 + 8.0 + 15.6)).abs() < 1e-3, "{h}");
    }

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

    #[test]
    fn lista_da_a_volta_como_antes() {
        // Com uma coluna, é a lista: descer da última volta à primeira, subir da primeira vai à última.
        assert_eq!(vertical_step(0, 4, 1, true), 1);
        assert_eq!(vertical_step(3, 4, 1, true), 0);
        assert_eq!(vertical_step(0, 4, 1, false), 3);
        assert_eq!(vertical_step(2, 4, 1, false), 1);
        assert_eq!(vertical_step(0, 0, 1, true), 0);
    }

    #[test]
    fn grade_desce_e_sobe_pela_mesma_coluna() {
        // Grade de 3 colunas com 8 itens: [0 1 2] [3 4 5] [6 7].
        assert_eq!(vertical_step(1, 8, 3, true), 4);
        assert_eq!(vertical_step(4, 8, 3, false), 1);
        // Descendo da última linha volta à primeira, na mesma coluna.
        assert_eq!(vertical_step(7, 8, 3, true), 1);
        assert_eq!(vertical_step(6, 8, 3, true), 0);
        // Subindo da primeira linha vai à última que tem a coluna.
        assert_eq!(vertical_step(0, 8, 3, false), 6);
        // Última linha [6 7]: a coluna 1 vai ao 7.
        assert_eq!(vertical_step(1, 8, 3, false), 7);
        assert_eq!(vertical_step(2, 8, 3, false), 5);
    }

    #[test]
    fn grade_incompleta_nunca_sai_do_intervalo() {
        for len in 1..12 {
            for cols in 1..5 {
                for sel in 0..len {
                    assert!(vertical_step(sel, len, cols, true) < len, "baixo {sel} {len} {cols}");
                    assert!(vertical_step(sel, len, cols, false) < len, "cima {sel} {len} {cols}");
                }
            }
        }
    }
}
