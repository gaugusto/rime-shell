//! Estado e interface: um popup (superfície layer-shell) por notificação, empilhados, e a
//! central de notificações com o histórico.
//!
//! Enquanto a central está aberta, as notificações não viram popups: entram direto na
//! lista. Ao abrir, os popups na tela (e a fila) passam para a central. Elas continuam
//! "vivas" para o app (a ação padrão ainda funciona pelo clique no item) até serem
//! fechadas pelo app, removidas ou limpas. O "não perturbe" faz o mesmo com as
//! notificações novas (exceto as críticas, se `dnd-critical`), com a central fechada.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use iced::advanced::text::Paragraph as _;
use iced::alignment::Vertical;
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, svg, text, Space};
use iced::{keyboard, Border, Color, Element, Length, Pixels, Size, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::icons::{Icon, IconFinder};
use rime_core::{Conf, Diagnostics, Palette};
use zbus::Connection;

use crate::dbus::{self, CloseReason, Command, Event, ServiceOptions};
use crate::history::{self, History};
use crate::notification::{IconSource, Notification, Urgency};
use crate::style::{LayerKind, Position, Settings, TextStyle};

/// Altura de linha usada no texto (padrão do iced: 1,3 × tamanho).
const LINE_HEIGHT: f32 = 1.3;
const TEXT_SPACING: f32 = 2.0;
const ACTIONS_SPACING: f32 = 8.0;
const ACTION_PADDING: [f32; 2] = [4.0, 10.0];
const TICK: Duration = Duration::from_millis(200);
/// Atualização das horas relativas ("há 5 min") com a central aberta.
const CLOCK: Duration = Duration::from_secs(30);
/// Espaço reservado à barra de rolagem da lista.
const SCROLLBAR: f32 = 10.0;

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Dbus(Event),
    Tick(Instant),
    Hover(u32, bool),
    Clicked(u32),
    Dismiss(u32),
    Action(u32, String),
    /// Clique num item da central.
    ItemClicked(u32),
    /// Botão × de um item da central.
    Remove(u32),
    Clear,
    CloseCenter,
    /// Botão "Não perturbe" da central.
    ToggleDnd,
    /// Atualiza as horas da central.
    Clock,
    /// Clique no painel (não fecha a central).
    Ignore,
    /// O tema ou o `colors.conf` mudou: reconverte as cores.
    PaletteChanged,
}

#[derive(Debug, Clone)]
enum IconHandle {
    Svg(svg::Handle),
    Raster(image::Handle),
}

struct Popup {
    n: Notification,
    surface: IcedId,
    height: u32,
    /// Margem atual da superfície (evita commits sem mudança).
    margin: (i32, i32, i32, i32),
    icon: Option<IconHandle>,
    /// Quando expira; `None` = não expira ou pausado (mouse em cima).
    deadline: Option<Instant>,
    /// Tempo que faltava quando o mouse entrou (para retomar depois).
    remaining: Option<Duration>,
}

pub struct App {
    settings: Settings,
    /// Configuração lida na inicialização (sem a paleta), para reconverter as cores.
    conf: Conf,
    /// Avisos já impressos; o recarregamento só imprime os novos.
    warned: HashSet<String>,
    options: ServiceOptions,
    conn: Option<Connection>,
    /// Visíveis, do mais perto do canto para o mais longe.
    popups: Vec<Popup>,
    queue: VecDeque<Notification>,
    icons: Option<IconFinder>,
    history: History<IconHandle>,
    /// Notificações ainda não fechadas (na tela, na fila ou só na central).
    alive: HashSet<u32>,
    /// Superfície da central, se aberta.
    center: Option<IcedId>,
    /// "Não perturbe" ligado.
    dnd: bool,
}

impl App {
    pub fn new(settings: Settings, options: ServiceOptions, conf: Conf, warned: Vec<String>) -> Self {
        Self::with_dnd(settings, options, conf, warned, crate::dnd::load())
    }

    /// Como `new`, com o estado do "não perturbe" dado (sem ler o disco).
    fn with_dnd(settings: Settings, options: ServiceOptions, conf: Conf, warned: Vec<String>, dnd: bool) -> Self {
        let icons = settings.icons.then(IconFinder::new);
        let history = History::new(settings.center.history);
        Self {
            settings,
            conf,
            warned: warned.into_iter().collect(),
            options,
            conn: None,
            popups: Vec::new(),
            queue: VecDeque::new(),
            icons,
            history,
            alive: HashSet::new(),
            center: None,
            dnd,
        }
    }

    pub fn namespace() -> String {
        crate::PROGRAM.to_string()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run_with(self.options.clone(), dbus::service).map(Message::Dbus),
            Subscription::run(rime_core::watch::palette_changes).map(|()| Message::PaletteChanged),
        ];
        if self.popups.iter().any(|p| p.deadline.is_some()) {
            subs.push(iced::time::every(TICK).map(Message::Tick));
        }
        if self.center.is_some() {
            subs.push(iced::time::every(CLOCK).map(|_| Message::Clock));
            subs.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::CloseCenter),
                _ => None,
            }));
        }
        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Dbus(Event::Ready(conn)) => {
                self.conn = Some(conn);
                self.changed()
            }
            Message::Dbus(Event::Failed(msg)) => {
                eprintln!("{}: {msg}", crate::PROGRAM);
                std::process::exit(1);
            }
            Message::Dbus(Event::Notify(n)) => self.notify(*n),
            Message::Dbus(Event::Close(id)) => self.close(id, CloseReason::ClosedByCall),
            Message::Dbus(Event::Command(command)) => match command {
                Command::ToggleCenter if self.center.is_some() => self.close_center(),
                Command::ToggleCenter | Command::OpenCenter => self.open_center(),
                Command::CloseCenter => self.close_center(),
                Command::ClearHistory => self.clear(),
                Command::ToggleDnd => self.set_dnd(!self.dnd),
                Command::EnableDnd => self.set_dnd(true),
                Command::DisableDnd => self.set_dnd(false),
            },
            Message::ToggleDnd => self.set_dnd(!self.dnd),
            Message::PaletteChanged => self.reload_palette(),
            Message::Tick(now) => {
                let expired: Vec<u32> =
                    self.popups.iter().filter(|p| p.deadline.is_some_and(|d| d <= now)).map(|p| p.n.id).collect();
                Task::batch(expired.into_iter().map(|id| self.close(id, CloseReason::Expired)))
            }
            Message::Hover(id, inside) => {
                if self.settings.pause_on_hover
                    && let Some(p) = self.popups.iter_mut().find(|p| p.n.id == id) {
                        let now = Instant::now();
                        if inside {
                            if let Some(d) = p.deadline.take() {
                                p.remaining = Some(d.saturating_duration_since(now));
                            }
                        } else if let Some(rem) = p.remaining.take() {
                            p.deadline = Some(now + rem.max(Duration::from_secs(1)));
                        }
                    }
                Task::none()
            }
            Message::Clicked(id) => {
                let default = self.popup(id).and_then(|p| p.n.default_action().map(String::from));
                match default {
                    Some(key) => self.invoke(id, key),
                    None => self.close(id, CloseReason::Dismissed),
                }
            }
            Message::Dismiss(id) => self.close(id, CloseReason::Dismissed),
            Message::Action(id, key) => self.invoke(id, key),
            Message::ItemClicked(id) => {
                let default = self.history.get(id).and_then(|e| e.n.default_action().map(String::from));
                match default {
                    Some(key) if self.alive.contains(&id) => {
                        Task::batch([self.invoke(id, key), self.close_center()])
                    }
                    _ => Task::none(),
                }
            }
            Message::Remove(id) => {
                self.history.remove(id);
                Task::batch([self.close(id, CloseReason::Dismissed), self.changed()])
            }
            Message::Clear => self.clear(),
            Message::CloseCenter => self.close_center(),
            Message::Clock | Message::Ignore => Task::none(),
            // Mensagens de controle das superfícies são tratadas pelo iced_layershell.
            _ => Task::none(),
        }
    }

    /// Recarrega a paleta (tema e `colors.conf`) e reconverte a aparência. Popups, central,
    /// histórico e "não perturbe" continuam como estão; as cores novas valem na próxima
    /// vez que cada superfície for desenhada.
    fn reload_palette(&mut self) -> Task<Message> {
        let mut diag = Diagnostics::new(crate::PROGRAM);
        let palette = Palette::load(&mut diag);
        self.settings = Settings::from_conf(&self.conf, &palette, &mut diag);
        for m in diag.messages() {
            if self.warned.insert(m.clone()) {
                eprintln!("{}: {m}", crate::PROGRAM);
            }
        }
        Task::none()
    }

    fn popup(&self, id: u32) -> Option<&Popup> {
        self.popups.iter().find(|p| p.n.id == id)
    }

    fn deadline_for(&self, n: &Notification) -> Option<Instant> {
        let timeout = match n.expire_ms {
            Some(ms) => Duration::from_millis(ms as u64),
            None => self.settings.timeout_for(n.urgency),
        };
        (!timeout.is_zero()).then(|| Instant::now() + timeout)
    }

    fn notify(&mut self, n: Notification) -> Task<Message> {
        let (closed, task) = self.store(n);
        Task::batch(
            std::iter::once(task).chain(closed.into_iter().map(|id| self.signal_closed(id, CloseReason::Expired))),
        )
    }

    /// Parte que muda o estado: guarda a notificação (histórico, popup ou fila). Devolve os ids
    /// que saíram de `alive` e precisam de `NotificationClosed` (quem chama envia os sinais),
    /// junto com a tarefa da interface. Cada id sai de `alive` uma vez, então sai uma vez.
    fn store(&mut self, n: Notification) -> (Vec<u32>, Task<Message>) {
        let mut closed = Vec::new();
        let mut tasks = Vec::new();
        // Saíram do histórico (substituídas pela tag ou além do limite): as que não estão na
        // tela nem na fila deixam de existir para o app. As visíveis são tratadas ao trocar o
        // popup ou o item da fila (em `notify_popup`).
        let removed = self.history.record(n.clone(), chrono::Local::now(), self.load_icon(&n));
        for id in removed {
            let visible = self.popups.iter().any(|p| p.n.id == id) || self.queue.iter().any(|q| q.id == id);
            if !visible && self.alive.remove(&id) {
                closed.push(id);
            }
        }
        tasks.push(self.changed());
        let quiet = self.dnd && !(self.settings.dnd_critical && n.urgency == Urgency::Critical);
        if (self.center.is_some() || quiet) && !n.transient {
            self.alive.insert(n.id);
            return (closed, Task::batch(tasks));
        }
        if quiet {
            // Transient no "não perturbe": não aparece nem fica no histórico.
            closed.push(n.id);
            return (closed, Task::batch(tasks));
        }
        let (replaced, task) = self.notify_popup(n);
        closed.extend(replaced);
        tasks.push(task);
        (closed, Task::batch(tasks))
    }

    /// Mostra o popup, ou põe na fila se a pilha está cheia. Uma substituição (mesmo id ou mesma
    /// tag do mesmo app) troca o popup ou o item da fila. Devolve os ids substituídos que
    /// deixaram de estar vivos.
    fn notify_popup(&mut self, n: Notification) -> (Vec<u32>, Task<Message>) {
        self.alive.insert(n.id);
        let mut replaced = Vec::new();
        // Substituição: mesmo id (replaces_id) ou mesma tag do mesmo app.
        let same = |o: &Notification| {
            o.id == n.id || (n.stack_tag.is_some() && o.stack_tag == n.stack_tag && o.app_name == n.app_name)
        };
        if let Some(i) = self.popups.iter().position(|p| same(&p.n)) {
            let icon = self.load_icon(&n);
            let height = measure(&n, &self.settings, icon.is_some());
            let deadline = self.deadline_for(&n);
            let old = self.popups[i].n.id;
            if old != n.id && self.alive.remove(&old) {
                replaced.push(old);
            }
            let p = &mut self.popups[i];
            p.n = n;
            p.icon = icon;
            p.deadline = deadline;
            p.remaining = None;
            let resize = (p.height != height).then(|| {
                p.height = height;
                Task::done(Message::SizeChange { id: p.surface, size: (self.settings.width as u32, height) })
            });
            let task = Task::batch(resize.into_iter().chain([self.restack()]));
            return (replaced, task);
        }
        if let Some(q) = self.queue.iter_mut().find(|q| same(q)) {
            let old = q.id;
            if old != n.id && self.alive.remove(&old) {
                replaced.push(old);
            }
            *q = n;
            return (replaced, Task::none());
        }
        if self.popups.len() >= self.settings.max_visible {
            self.queue.push_back(n);
            return (replaced, Task::none());
        }
        (replaced, self.show(n))
    }

    fn show(&mut self, n: Notification) -> Task<Message> {
        let icon = self.load_icon(&n);
        let height = measure(&n, &self.settings, icon.is_some());
        let popup = Popup {
            icon,
            deadline: self.deadline_for(&n),
            remaining: None,
            surface: IcedId::unique(),
            height,
            margin: (0, 0, 0, 0),
            n,
        };
        let surface = popup.surface;
        let index = if self.settings.newest_on_top { 0 } else { self.popups.len() };
        self.popups.insert(index, popup);
        let margin = self.margin_at(index);
        self.popups[index].margin = margin;

        let s = &self.settings;
        let settings = NewLayerShellSettings {
            size: Some((s.width as u32, height)),
            layer: match s.layer {
                LayerKind::Overlay => Layer::Overlay,
                LayerKind::Top => Layer::Top,
            },
            anchor: anchor(s.position),
            exclusive_zone: None,
            margin: Some(margin),
            keyboard_interactivity: KeyboardInteractivity::None,
            output_option: OutputOption::Active,
            events_transparent: false,
            namespace: Some(crate::PROGRAM.to_string()),
        };
        Task::batch([Task::done(Message::NewLayerShell { settings, id: surface }), self.restack()])
    }

    fn invoke(&mut self, id: u32, key: String) -> Task<Message> {
        let resident = self.popup(id).map(|p| &p.n).or(self.history.get(id).map(|e| &e.n)).is_some_and(|n| n.resident);
        let signal = match &self.conn {
            Some(conn) => Task::future(dbus::emit_action(conn.clone(), id, key)).discard(),
            None => Task::none(),
        };
        if resident { signal } else { Task::batch([signal, self.close(id, CloseReason::Dismissed)]) }
    }

    fn close(&mut self, id: u32, reason: CloseReason) -> Task<Message> {
        let mut tasks = Vec::new();
        if let Some(i) = self.popups.iter().position(|p| p.n.id == id) {
            let p = self.popups.remove(i);
            tasks.push(Task::done(Message::RemoveWindow(p.surface)));
            // Abre espaço: mostra a próxima da fila.
            if let Some(next) = self.queue.pop_front() {
                tasks.push(self.show(next));
            }
            tasks.push(self.restack());
        } else if let Some(i) = self.queue.iter().position(|q| q.id == id) {
            self.queue.remove(i);
        }
        if self.alive.remove(&id) {
            tasks.push(self.signal_closed(id, reason));
        }
        Task::batch(tasks)
    }

    fn signal_closed(&self, id: u32, reason: CloseReason) -> Task<Message> {
        match &self.conn {
            Some(conn) => Task::future(dbus::emit_closed(conn.clone(), id, reason)).discard(),
            None => Task::none(),
        }
    }

    /// Avisa no D-Bus que o histórico ou a central mudou.
    fn changed(&self) -> Task<Message> {
        let (count, open, dnd) = (self.history.len() as u32, self.center.is_some(), self.dnd);
        dbus::set_status(count, open, dnd);
        match &self.conn {
            Some(conn) => Task::future(dbus::emit_changed(conn.clone(), count, open, dnd)).discard(),
            None => Task::none(),
        }
    }

    fn set_dnd(&mut self, on: bool) -> Task<Message> {
        if self.dnd == on {
            return Task::none();
        }
        self.dnd = on;
        crate::dnd::save(on);
        self.changed()
    }

    /// Abre a central. Os popups na tela e a fila passam para ela.
    fn open_center(&mut self) -> Task<Message> {
        if self.center.is_some() {
            return Task::none();
        }
        let mut tasks: Vec<_> =
            self.popups.drain(..).map(|p| Task::done(Message::RemoveWindow(p.surface))).collect();
        self.queue.clear();
        let id = IcedId::unique();
        self.center = Some(id);
        let settings = NewLayerShellSettings {
            size: Some((0, 0)),
            layer: Layer::Overlay,
            anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
            // Respeita as zonas reservadas: a barra continua visível e clicável.
            exclusive_zone: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            output_option: OutputOption::Active,
            events_transparent: false,
            namespace: Some(format!("{}-center", crate::PROGRAM)),
        };
        tasks.push(Task::done(Message::NewLayerShell { settings, id }));
        tasks.push(self.changed());
        Task::batch(tasks)
    }

    fn close_center(&mut self) -> Task<Message> {
        match self.center.take() {
            Some(id) => Task::batch([Task::done(Message::RemoveWindow(id)), self.changed()]),
            None => Task::none(),
        }
    }

    /// Limpa o histórico e fecha todas as notificações (popups, fila e central).
    fn clear(&mut self) -> Task<Message> {
        let mut tasks: Vec<_> =
            self.popups.drain(..).map(|p| Task::done(Message::RemoveWindow(p.surface))).collect();
        self.queue.clear();
        self.history.clear();
        let alive: Vec<u32> = self.alive.drain().collect();
        tasks.extend(alive.into_iter().map(|id| self.signal_closed(id, CloseReason::Dismissed)));
        tasks.push(self.changed());
        Task::batch(tasks)
    }

    /// Margem (top, right, bottom, left) do popup na posição `index` da pilha.
    fn margin_at(&self, index: usize) -> (i32, i32, i32, i32) {
        let s = &self.settings;
        let offset = s.margin
            + self.popups.iter().take(index).map(|p| p.height as f32 + s.gap).sum::<f32>();
        let (offset, side) = (offset.round() as i32, s.margin.round() as i32);
        let (top, bottom) = if s.position.is_top() { (offset, 0) } else { (0, offset) };
        let (right, left) = match s.position {
            Position::TopRight | Position::BottomRight => (side, 0),
            Position::TopLeft | Position::BottomLeft => (0, side),
            Position::Top | Position::Bottom => (0, 0),
        };
        (top, right, bottom, left)
    }

    /// Reposiciona as superfícies cuja margem mudou (depois de abrir, fechar ou redimensionar).
    fn restack(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for i in 0..self.popups.len() {
            let margin = self.margin_at(i);
            if self.popups[i].margin != margin {
                self.popups[i].margin = margin;
                tasks.push(Task::done(Message::MarginChange { id: self.popups[i].surface, margin }));
            }
        }
        Task::batch(tasks)
    }

    fn load_icon(&self, n: &Notification) -> Option<IconHandle> {
        let finder = self.icons.as_ref()?;
        match n.icon.as_ref()? {
            IconSource::Pixels(img) => {
                Some(IconHandle::Raster(image::Handle::from_rgba(img.width, img.height, img.rgba.clone())))
            }
            IconSource::Named(name) => match finder.find(name)? {
                Icon::Svg(p) => Some(IconHandle::Svg(svg::Handle::from_path(p))),
                Icon::Raster(p) => Some(IconHandle::Raster(image::Handle::from_path(p))),
            },
        }
    }

    pub fn view(&self, window: IcedId) -> Element<'_, Message> {
        if self.center == Some(window) {
            return self.view_center();
        }
        let Some(p) = self.popups.iter().find(|p| p.surface == window) else {
            return Space::new().into();
        };
        let s = &self.settings;
        let n = &p.n;
        let layout = Layout::compute(n, s, p.icon.is_some(), s.width);

        let mut texts = column![].spacing(TEXT_SPACING);
        if layout.app_name > 0.0 {
            texts = texts.push(label(&n.app_name, &s.app_name, layout.app_name));
        }
        texts = texts.push(label(&n.summary, &s.summary, layout.summary));
        if layout.body > 0.0 {
            texts = texts.push(label(&n.body, &s.body, layout.body));
        }

        let mut main = row![].spacing(s.spacing);
        if let Some(icon) = &p.icon {
            let size = s.icon_size;
            main = main.push(match icon {
                IconHandle::Svg(h) => Element::from(svg(h.clone()).width(size).height(size)),
                IconHandle::Raster(h) => image(h.clone()).width(size).height(size).into(),
            });
        }
        main = main.push(texts.width(Length::Fill));

        let mut content = column![main].spacing(ACTIONS_SPACING);
        if layout.actions > 0.0 {
            let mut actions = row![].spacing(8);
            for (key, label_text) in n.button_actions() {
                actions = actions.push(action_button(n.id, key, label_text, s));
            }
            content = content.push(actions);
        }

        let (background, border_color) = s.colors_for(n.urgency);
        let (radius, border_width) = (s.radius, s.border_width);
        let popup = container(content)
            .padding(s.padding + border_width)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border { color: border_color, width: border_width, radius: radius.into() },
                ..container::Style::default()
            });

        mouse_area(popup)
            .on_press(Message::Clicked(n.id))
            .on_right_press(Message::Dismiss(n.id))
            .on_middle_press(Message::Dismiss(n.id))
            .on_enter(Message::Hover(n.id, true))
            .on_exit(Message::Hover(n.id, false))
            .into()
    }
}

impl App {
    fn view_center(&self) -> Element<'_, Message> {
        let s = &self.settings;
        let c = &s.center;
        let now = chrono::Local::now();

        let title = text("Notificações").size(c.title.size).font(c.title.font).color(c.title.color);
        let count = text(match self.history.len() {
            0 => String::new(),
            1 => "1 notificação".to_string(),
            n => format!("{n} notificações"),
        })
        .size(c.time.size)
        .font(c.time.font)
        .color(c.time.color);
        let clear = (!self.history.is_empty()).then_some(Message::Clear);
        let header = row![
            column![title, count].spacing(2).width(Length::Fill),
            self.dnd_button(),
            action_button_with("Limpar tudo", clear, s),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let list: Element<'_, Message> = if self.history.is_empty() {
            container(text("Nenhuma notificação").size(c.time.size + 2.0).font(c.time.font).color(c.time.color))
                .center(Length::Fill)
                .into()
        } else {
            let item_width = c.width - 2.0 * (c.padding + c.border_width) - SCROLLBAR;
            let items = self.history.iter().map(|e| self.view_item(e, item_width, now));
            scrollable(column(items).spacing(c.gap).padding(iced::Padding { right: SCROLLBAR, ..Default::default() }))
                .height(Length::Fill)
                .into()
        };

        let (background, border, radius, border_width) = (c.background, c.border, c.radius, c.border_width);
        let panel = container(column![header, list].spacing(c.gap + 4.0))
            .padding(c.padding + border_width)
            .width(c.width)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border { color: border, width: border_width, radius: radius.into() },
                ..container::Style::default()
            });
        let area = container(mouse_area(panel).on_press(Message::Ignore))
            .padding(c.margin)
            .width(Length::Fill)
            .height(Length::Fill);
        let area = match s.position {
            Position::TopLeft | Position::BottomLeft => area.align_left(Length::Fill),
            Position::Top | Position::Bottom => area.center_x(Length::Fill),
            Position::TopRight | Position::BottomRight => area.align_right(Length::Fill),
        };
        // Clique fora do painel fecha.
        mouse_area(area.style(|_| container::Style { background: Some(Color::TRANSPARENT.into()), ..Default::default() }))
            .on_press(Message::CloseCenter)
            .into()
    }

    /// Botão "Não perturbe": com as cores `dnd-*` quando ligado.
    fn dnd_button(&self) -> Element<'_, Message> {
        let s = &self.settings;
        if !self.dnd {
            return action_button_with("Não perturbe", Some(Message::ToggleDnd), s);
        }
        let (bg, fg, radius) = (s.center.dnd_background, s.center.dnd_foreground, s.action_radius);
        button(text("Não perturbe").size(s.action.size).font(s.action.font).shaping(Shaping::Advanced))
            .padding(ACTION_PADDING)
            .on_press(Message::ToggleDnd)
            .style(move |_, status| button::Style {
                background: Some(
                    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        bg.scale_alpha(0.85)
                    } else {
                        bg
                    }
                    .into(),
                ),
                text_color: fg,
                border: Border { radius: radius.into(), ..Border::default() },
                ..button::Style::default()
            })
            .into()
    }

    fn view_item<'a>(
        &'a self,
        e: &'a history::Entry<IconHandle>,
        width: f32,
        now: chrono::DateTime<chrono::Local>,
    ) -> Element<'a, Message> {
        let s = &self.settings;
        let n = &e.n;
        let layout = Layout::compute(n, s, e.icon.is_some(), width);

        let app = if n.app_name.trim().is_empty() { "" } else { n.app_name.as_str() };
        let close = button(text("×").size(s.summary.size).color(s.center.time.color).line_height(1.0))
            .padding([0, 4])
            .on_press(Message::Remove(n.id))
            .style(|_, _| button::Style::default());
        let header = row![
            text(app).size(s.app_name.size).font(s.app_name.font).color(s.app_name.color).width(Length::Fill),
            text(history::when(e.received, now)).size(s.center.time.size).font(s.center.time.font).color(s.center.time.color),
            close,
        ]
        .spacing(6)
        .align_y(Vertical::Center);

        let mut texts = column![label(&n.summary, &s.summary, layout.summary)].spacing(TEXT_SPACING);
        if layout.body > 0.0 {
            texts = texts.push(label(&n.body, &s.body, layout.body));
        }
        let mut main = row![].spacing(s.spacing);
        if let Some(icon) = &e.icon {
            let size = s.icon_size;
            main = main.push(match icon {
                IconHandle::Svg(h) => Element::from(svg(h.clone()).width(size).height(size)),
                IconHandle::Raster(h) => image(h.clone()).width(size).height(size).into(),
            });
        }
        main = main.push(texts.width(Length::Fill));

        let (background, border_color) = s.colors_for(n.urgency);
        let (radius, border_width) = (s.radius, s.border_width);
        let card = container(column![header, main].spacing(4))
            .padding(s.padding + border_width)
            .width(Length::Fill)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border { color: border_color, width: border_width, radius: radius.into() },
                ..container::Style::default()
            });
        mouse_area(card).on_press(Message::ItemClicked(n.id)).into()
    }
}

fn anchor(position: Position) -> Anchor {
    match position {
        Position::TopLeft => Anchor::Top | Anchor::Left,
        Position::Top => Anchor::Top,
        Position::TopRight => Anchor::Top | Anchor::Right,
        Position::BottomLeft => Anchor::Bottom | Anchor::Left,
        Position::Bottom => Anchor::Bottom,
        Position::BottomRight => Anchor::Bottom | Anchor::Right,
    }
}

/// Texto com altura fixa (já medida) e corte do que passar do limite de linhas.
fn label<'a>(content: &'a str, style: &TextStyle, height: f32) -> Element<'a, Message> {
    container(
        text(content)
            .size(style.size)
            .font(style.font)
            .color(style.color)
            .shaping(Shaping::Advanced)
            .wrapping(Wrapping::WordOrGlyph),
    )
    .height(Length::Fixed(height))
    .clip(true)
    .into()
}

fn action_button<'a>(id: u32, key: &str, label_text: &'a str, s: &Settings) -> Element<'a, Message> {
    action_button_with(label_text, Some(Message::Action(id, key.to_string())), s)
}

/// Botão no estilo das ações; sem mensagem fica desativado (esmaecido).
fn action_button_with<'a>(label_text: &'a str, message: Option<Message>, s: &Settings) -> Element<'a, Message> {
    let (bg, hover, fg, radius) = (s.action_background, s.action_hover, s.action.color, s.action_radius);
    button(text(label_text).size(s.action.size).font(s.action.font).shaping(Shaping::Advanced))
        .padding(ACTION_PADDING)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: Some(if matches!(status, button::Status::Hovered | button::Status::Pressed) { hover } else { bg }.into()),
            text_color: if status == button::Status::Disabled { fg.scale_alpha(0.4) } else { fg },
            border: Border { radius: radius.into(), ..Border::default() },
            ..button::Style::default()
        })
        .into()
}

/// Alturas (em px) de cada parte do popup, medidas com o mesmo motor de texto do iced.
struct Layout {
    app_name: f32,
    summary: f32,
    body: f32,
    actions: f32,
    total: f32,
}

impl Layout {
    /// `width`: largura externa do cartão (popup ou item da central).
    fn compute(n: &Notification, s: &Settings, has_icon: bool, width: f32) -> Self {
        let inner = width - 2.0 * (s.padding + s.border_width);
        let text_width = (inner - if has_icon { s.icon_size + s.spacing } else { 0.0 }).max(20.0);

        let app_name = if s.show_app_name && !n.app_name.trim().is_empty() {
            s.app_name.size * LINE_HEIGHT
        } else {
            0.0
        };
        let summary = clamp_lines(measure_text(&n.summary, &s.summary, text_width), &s.summary, s.max_summary_lines);
        let body = if n.body.is_empty() || s.max_body_lines == 0 {
            0.0
        } else {
            clamp_lines(measure_text(&n.body, &s.body, text_width), &s.body, s.max_body_lines)
        };
        let parts = [app_name, summary, body].iter().filter(|h| **h > 0.0).count();
        let text_h = app_name + summary + body + TEXT_SPACING * parts.saturating_sub(1) as f32;
        let main_h = if has_icon { text_h.max(s.icon_size) } else { text_h };
        let actions = if n.button_actions().next().is_some() {
            s.action.size * LINE_HEIGHT + 2.0 * ACTION_PADDING[0]
        } else {
            0.0
        };
        let content = main_h + if actions > 0.0 { ACTIONS_SPACING + actions } else { 0.0 };
        let total = content + 2.0 * (s.padding + s.border_width);
        Self { app_name, summary, body, actions, total }
    }
}

fn clamp_lines(height: f32, style: &TextStyle, max_lines: usize) -> f32 {
    let line = style.size * LINE_HEIGHT;
    height.max(line).min(line * max_lines as f32)
}

fn measure_text(content: &str, style: &TextStyle, width: f32) -> f32 {
    type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
    let paragraph = Paragraph::with_text(iced::advanced::Text {
        content,
        bounds: Size::new(width, f32::INFINITY),
        size: Pixels(style.size),
        line_height: LineHeight::default(),
        font: style.font,
        align_x: iced::advanced::text::Alignment::Default,
        align_y: Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::WordOrGlyph,
    });
    paragraph.min_bounds().height
}

/// Altura total do popup em pixels inteiros (`has_icon`: o ícone foi encontrado e carregado).
fn measure(n: &Notification, s: &Settings, has_icon: bool) -> u32 {
    Layout::compute(n, s, has_icon, s.width).total.ceil() as u32
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification::Urgency;
    use rime_core::colors::DEFAULT_COLORS;

    /// App com a configuração padrão, sem D-Bus, sem ícones e com o "não perturbe" desligado.
    fn nova_app(max_visible: usize) -> App {
        let mut d = Diagnostics::new("teste");
        let palette = Palette::from_conf(&Conf::parse(DEFAULT_COLORS, "colors", &mut d), &mut d);
        let conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let mut settings = Settings::from_conf(&conf, &palette, &mut d);
        settings.max_visible = max_visible;
        settings.icons = false;
        App::with_dnd(settings, ServiceOptions { replace: false }, conf, Vec::new(), false)
    }

    fn n(id: u32, app: &str, tag: Option<&str>) -> Notification {
        Notification {
            id,
            app_name: app.into(),
            summary: format!("n{id}"),
            body: String::new(),
            icon: None,
            actions: Vec::new(),
            urgency: Urgency::Normal,
            expire_ms: None,
            stack_tag: tag.map(String::from),
            resident: false,
            transient: false,
        }
    }

    fn vivos(app: &App) -> Vec<u32> {
        let mut v: Vec<u32> = app.alive.iter().copied().collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn substituicao_por_tag_no_popup_devolve_o_antigo_uma_vez() {
        let mut app = nova_app(3);
        let (fechados, _) = app.store(n(1, "a", Some("vol")));
        assert!(fechados.is_empty());
        let (fechados, _) = app.store(n(2, "a", Some("vol")));
        assert_eq!(fechados, [1]);
        assert_eq!(vivos(&app), [2]);
        assert_eq!(app.popups.len(), 1);
        let (fechados, _) = app.store(n(3, "a", Some("vol")));
        assert_eq!(fechados, [2]);
        assert_eq!(vivos(&app), [3]);
    }

    #[test]
    fn substituicao_por_tag_na_fila_devolve_o_antigo_uma_vez() {
        let mut app = nova_app(1);
        assert!(app.store(n(1, "a", None)).0.is_empty());
        assert!(app.store(n(2, "a", Some("vol"))).0.is_empty());
        assert_eq!(app.queue.len(), 1);
        let (fechados, _) = app.store(n(3, "a", Some("vol")));
        assert_eq!(fechados, [2]);
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.queue[0].id, 3);
        assert_eq!(vivos(&app), [1, 3]);
    }

    #[test]
    fn substituicao_com_a_central_aberta_passa_pelo_historico() {
        // Com a central aberta, as notificações vão direto para a lista (sem popup).
        let mut app = nova_app(3);
        app.center = Some(IcedId::unique());
        assert!(app.store(n(1, "a", Some("vol"))).0.is_empty());
        let (fechados, _) = app.store(n(2, "a", Some("vol")));
        assert_eq!(fechados, [1]);
        assert_eq!(vivos(&app), [2]);
    }

    #[test]
    fn mesmo_id_nao_fecha_nada() {
        let mut app = nova_app(3);
        let _ = app.store(n(1, "a", Some("vol")));
        assert!(app.store(n(1, "a", Some("vol"))).0.is_empty());
        assert_eq!(vivos(&app), [1]);

        let mut app = nova_app(1);
        let _ = app.store(n(1, "a", None));
        let _ = app.store(n(2, "a", None));
        assert!(app.store(n(2, "a", None)).0.is_empty());
        assert_eq!(vivos(&app), [1, 2]);
    }

    #[test]
    fn tag_de_outro_app_nao_substitui() {
        let mut app = nova_app(3);
        let _ = app.store(n(1, "a", Some("vol")));
        let (fechados, _) = app.store(n(2, "b", Some("vol")));
        assert!(fechados.is_empty());
        assert_eq!(app.popups.len(), 2);
        assert_eq!(vivos(&app), [1, 2]);
    }
}
