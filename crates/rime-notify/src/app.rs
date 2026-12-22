//! Estado e interface: um popup (superfície layer-shell) por notificação, empilhados, e a
//! central de notificações com o histórico.
//!
//! Enquanto a central está aberta, as notificações não viram popups: entram direto na
//! lista. Ao abrir, os popups na tela (e a fila) passam para a central. Elas continuam
//! "vivas" para o app (a ação padrão ainda funciona pelo clique no item) até serem
//! fechadas pelo app, removidas ou limpas. O "não perturbe" faz o mesmo com as
//! notificações novas (exceto as críticas, se `dnd-critical`), com a central fechada.
//!
//! Sombra: a superfície de cada popup (e do painel da central) é maior que o cartão pelo
//! `extent` da sombra; a margem é descontada desse espaço, então o cartão fica no lugar de
//! sempre e a sombra cabe na superfície. Cliques na sombra não chegam ao cartão.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use iced::advanced::text::Paragraph as _;
use iced::futures::Stream;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, svg, text, Space};
use iced::{keyboard, Border, Color, Element, Length, Padding, Pixels, Shadow, Size, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::icons::{Icon, IconFinder};
use rime_core::value::{Corners, Sides};
use zbus::Connection;

use crate::accent;
use crate::dbus::{self, CloseReason, Command, Event, ServiceOptions};
use crate::history::{self, History};
use crate::notification::{IconSource, Notification, Urgency};
use crate::style::{LayerKind, Look, Position, Settings, Side, TextStyle};

/// Altura de linha usada no texto (padrão do iced: 1,3 × tamanho).
const LINE_HEIGHT: f32 = 1.3;
const TICK: Duration = Duration::from_millis(200);
/// Atualização das horas relativas ("há 5 min") com a central aberta.
const CLOCK: Duration = Duration::from_secs(30);
/// Espaço reservado à barra de rolagem da lista.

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
    /// O tema, o `colors.conf`, o perfil ou o `.conf` mudou: relê a aparência.
    AppearanceChanged,
}

#[derive(Debug, Clone)]
enum IconHandle {
    Svg(svg::Handle),
    Raster(image::Handle),
}

struct Popup {
    n: Notification,
    surface: IcedId,
    /// Altura do cartão (sem a folga da sombra).
    height: u32,
    /// Tamanho atual da superfície (cartão mais a folga da sombra).
    size: (u32, u32),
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
    /// Avisos já impressos; a recarga só imprime os novos.
    warned: HashSet<String>,
    options: ServiceOptions,
    conn: Option<Connection>,
    /// `.conf` do programa (para observar mudanças).
    conf_path: Option<PathBuf>,
    /// `--config` da linha de comando (para recarregar do mesmo arquivo).
    custom: Option<PathBuf>,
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
    pub fn new(
        settings: Settings,
        options: ServiceOptions,
        warned: Vec<String>,
        conf_path: Option<PathBuf>,
        custom: Option<PathBuf>,
    ) -> Self {
        Self::with_dnd(settings, options, warned, conf_path, custom, crate::dnd::load())
    }

    /// Como `new`, com o estado do "não perturbe" dado (sem ler o disco).
    fn with_dnd(
        settings: Settings,
        options: ServiceOptions,
        warned: Vec<String>,
        conf_path: Option<PathBuf>,
        custom: Option<PathBuf>,
        dnd: bool,
    ) -> Self {
        let icons = settings.icons.then(IconFinder::new);
        let history = History::new(settings.center.history);
        Self {
            settings,
            warned: warned.into_iter().collect(),
            options,
            conn: None,
            conf_path,
            custom,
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
            Subscription::run_with(self.conf_path.clone(), appearance).map(|()| Message::AppearanceChanged),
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
            Message::AppearanceChanged => self.reload(),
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

    /// Relê o `.conf`, o perfil e as cores e aplica a aparência aos popups e à central. Popups,
    /// fila, histórico, "não perturbe" e os tempos de expiração continuam como estão. Se o
    /// `.conf` não puder ser lido (no meio de uma gravação), mantém a aparência atual.
    fn reload(&mut self) -> Task<Message> {
        if let Some(path) = &self.conf_path
            && path.exists()
            && std::fs::read_to_string(path).is_err()
        {
            return Task::none();
        }
        let mut loaded = rime_core::reload(crate::PROGRAM, crate::DEFAULT_CONF, self.custom.as_deref());
        let settings = Settings::from_conf(&loaded.conf, &loaded.palette, &mut loaded.diagnostics);
        for m in loaded.diagnostics.messages() {
            if self.warned.insert(m.clone()) {
                eprintln!("{}: {m}", crate::PROGRAM);
            }
        }
        self.apply(settings)
    }

    /// Troca a aparência: recalcula alturas, ícones, superfícies e margens dos popups. Recria a
    /// superfície só quando a âncora ou a camada mudam.
    fn apply(&mut self, settings: Settings) -> Task<Message> {
        let old = std::mem::replace(&mut self.settings, settings);
        if old.icons != self.settings.icons {
            self.icons = self.settings.icons.then(IconFinder::new);
        }
        self.history.set_limit(self.settings.center.history);
        let mut heights = Vec::new();
        for p in &self.popups {
            let icon = self.load_icon(&p.n);
            heights.push((measure(&p.n, &self.settings, icon.is_some()), icon));
        }
        for (p, (height, icon)) in self.popups.iter_mut().zip(heights) {
            p.height = height;
            p.icon = icon;
        }
        // Âncora ou camada mudam: as superfícies são recriadas. Senão, o tamanho muda no lugar
        // (SizeChange) e as margens são reposicionadas.
        if old.position != self.settings.position || old.layer != self.settings.layer {
            let mut tasks = Vec::new();
            for i in 0..self.popups.len() {
                tasks.extend(self.recreate_popup(i));
            }
            tasks.push(self.restack());
            return Task::batch(tasks);
        }
        // Todo popup recebe o tamanho, mesmo sem mudar: o pedido faz o compositor redesenhar a
        // superfície logo (sem ele, a nova aparência só aparecia no próximo evento, ~1 s depois).
        let mut tasks = Vec::new();
        for i in 0..self.popups.len() {
            let size = self.surface_size(self.popups[i].height);
            let p = &mut self.popups[i];
            p.size = size;
            tasks.push(Task::done(Message::SizeChange { id: p.surface, size }));
        }
        tasks.push(self.restack());
        Task::batch(tasks)
    }

    /// Recria a superfície do popup `i` com o tamanho e a margem atuais (a pilha vale). A nova
    /// superfície entra no lugar da antiga, sem mudar a ordem.
    fn recreate_popup(&mut self, i: usize) -> Vec<Task<Message>> {
        let old = self.popups[i].surface;
        let id = IcedId::unique();
        let margin = self.margin_at(i);
        let size = self.surface_size(self.popups[i].height);
        let p = &mut self.popups[i];
        p.surface = id;
        p.margin = margin;
        p.size = size;
        let settings = self.popup_settings(self.popups[i].height, margin);
        vec![Task::done(Message::RemoveWindow(old)), Task::done(Message::NewLayerShell { settings, id })]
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
            let resized = p.height != height;
            p.height = height;
            let resize = if resized {
                let size = self.surface_size(height);
                let p = &mut self.popups[i];
                p.size = size;
                vec![Task::done(Message::SizeChange { id: p.surface, size })]
            } else {
                Vec::new()
            };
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
            size: self.surface_size(height),
            margin: (0, 0, 0, 0),
            n,
        };
        let surface = popup.surface;
        let index = if self.settings.newest_on_top { 0 } else { self.popups.len() };
        self.popups.insert(index, popup);
        let margin = self.margin_at(index);
        self.popups[index].margin = margin;

        let settings = self.popup_settings(height, margin);
        Task::batch([Task::done(Message::NewLayerShell { settings, id: surface }), self.restack()])
    }

    /// Configuração de uma superfície de popup com a altura de cartão dada.
    fn popup_settings(&self, height: u32, margin: (i32, i32, i32, i32)) -> NewLayerShellSettings {
        let s = &self.settings;
        NewLayerShellSettings {
            size: Some(self.surface_size(height)),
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
        }
    }

    /// Folga da sombra dos popups (zero sem sombra).
    fn extent(&self) -> Sides {
        self.settings.shadow.map(|sh| sh.extent()).unwrap_or_default()
    }

    /// Tamanho da superfície de um popup: o cartão mais a folga da sombra.
    fn surface_size(&self, height: u32) -> (u32, u32) {
        let e = self.extent();
        let w = (self.settings.width + e.horizontal()).round() as u32;
        let h = (height as f32 + e.vertical()).round() as u32;
        (w, h)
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

    /// Margem (top, right, bottom, left) da superfície do popup na posição `index` da pilha. A
    /// folga da sombra sai da margem, para o cartão ficar onde ficaria sem sombra.
    fn margin_at(&self, index: usize) -> (i32, i32, i32, i32) {
        let s = &self.settings;
        let e = self.extent();
        let stack = self.popups.iter().take(index).map(|p| p.height as f32 + s.gap).sum::<f32>();
        let (top, bottom) = if s.position.is_top() {
            (s.margin.top + stack - e.top, 0.0)
        } else {
            (0.0, s.margin.bottom + stack - e.bottom)
        };
        let (right, left) = match s.position {
            Position::TopRight | Position::BottomRight => (s.margin.right - e.right, 0.0),
            Position::TopLeft | Position::BottomLeft => (0.0, s.margin.left - e.left),
            Position::Top | Position::Bottom => (0.0, 0.0),
        };
        (top.round() as i32, right.round() as i32, bottom.round() as i32, left.round() as i32)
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
        let look = *s.look(n.urgency);
        let (frame, accent) = chrome(s.padding, &look);
        let layout = Layout::compute(n, s, p.icon.is_some(), s.width, frame, accent);

        let mut content = column![main_row(s, p.icon.as_ref(), texts(n, s, &layout, look.foreground, true))];
        if layout.actions > 0.0 {
            let mut actions = row![].spacing(s.action.spacing);
            for (key, label_text) in n.button_actions() {
                actions = actions.push(action_button(n.id, key, label_text, s));
            }
            content = content.spacing(s.actions_gap).push(actions);
        }

        let card = card(content.into(), &look, s.radius, s.padding, s.shadow.map(Into::into), Length::Fill);
        let card = mouse_area(card)
            .on_press(Message::Clicked(n.id))
            .on_right_press(Message::Dismiss(n.id))
            .on_middle_press(Message::Dismiss(n.id))
            .on_enter(Message::Hover(n.id, true))
            .on_exit(Message::Hover(n.id, false));
        // A folga da sombra fica fora do cartão: cliques nela não chegam ao popup.
        container(card).padding(Padding::from(self.extent())).width(Length::Fill).height(Length::Fill).into()
    }
}

/// Textos do cartão (resumo e corpo; o nome do app só no popup, pois o item da central o mostra no
/// cabeçalho) na altura medida.
fn texts<'a>(n: &'a Notification, s: &'a Settings, layout: &Layout, summary_color: Color, app: bool) -> Element<'a, Message> {
    let mut summary = s.summary;
    summary.color = summary_color;
    let mut texts = column![].spacing(s.text_gap);
    if app && layout.app_name > 0.0 {
        texts = texts.push(label(&n.app_name, &s.app_name, layout.app_name));
    }
    texts = texts.push(label(&n.summary, &summary, layout.summary));
    if layout.body > 0.0 {
        texts = texts.push(label(&n.body, &s.body, layout.body));
    }
    texts.width(Length::Fill).into()
}

impl App {
    fn view_center(&self) -> Element<'_, Message> {
        let s = &self.settings;
        let c = &s.center;
        let now = chrono::Local::now();

        let title = text(&c.title_text).size(c.title.size).font(c.title.font).color(c.title.color).align_x(c.title.align);
        let count = c.show_count.then(|| {
            let label = match self.history.len() {
                0 => String::new(),
                1 => c.count_one_text.clone(),
                n => c.count_text.replace("{n}", &n.to_string()),
            };
            text(label).size(c.count.size).font(c.count.font).color(c.count.color)
        });
        let clear = (!self.history.is_empty()).then_some(Message::Clear);
        let heading = match count {
            Some(count) => column![title, count].spacing(c.title_gap),
            None => column![title],
        };
        let header = row![heading.width(Length::Fill), self.dnd_button(), action_button_with(&c.clear_text, clear, s)]
            .spacing(c.header_spacing)
            .align_y(Vertical::Center);

        let auto = c.auto_height;
        let list: Element<'_, Message> = if self.history.is_empty() {
            let empty = text(&c.empty_text).size(c.time.size + 2.0).font(c.time.font).color(c.time.color);
            if auto { container(empty).padding(c.padding).into() } else { container(empty).center(Length::Fill).into() }
        } else {
            let sb = c.scrollbar;
            let item_width = c.width - c.padding.horizontal() - 2.0 * c.border_width - sb.width;
            let items = self.history.iter().map(|e| self.view_item(e, item_width, now));
            let height = if auto { Length::Shrink } else { Length::Fill };
            scrollable(column(items).spacing(c.gap).padding(Padding { right: sb.width, ..Default::default() }))
                .height(height)
                .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(sb.width).scroller_width(sb.width)))
                .style(move |theme, status| {
                    // Sem cores no `.conf`, fica o estilo padrão do iced; `radius` vale sempre.
                    let mut st = scrollable::default(theme, status);
                    st.vertical_rail.border.radius = sb.radius.into();
                    st.vertical_rail.scroller.border.radius = sb.radius.into();
                    if let Some(color) = sb.color {
                        st.vertical_rail.scroller.background = color.into();
                    }
                    if let Some(track) = sb.track {
                        st.vertical_rail.background = Some(track.into());
                    }
                    st
                })
                .into()
        };

        let (background, border, radius, border_width) = (c.background, c.border, c.radius, c.border_width);
        let shadow = c.shadow.map(Shadow::from).unwrap_or_default();
        let frame = Padding::from(Sides { top: c.padding.top + border_width, right: c.padding.right + border_width, bottom: c.padding.bottom + border_width, left: c.padding.left + border_width });
        let panel = container(column![header, list].spacing(c.header_gap))
            .padding(frame)
            .width(c.width)
            .height(if auto { Length::Shrink } else { Length::Fill })
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border { color: border, width: border_width, radius: radius.into() },
                shadow,
                ..container::Style::default()
            });
        let panel = if auto && c.max_height > 0.0 { panel.max_height(c.max_height) } else { panel };
        let area = container(mouse_area(panel).on_press(Message::Ignore))
            .padding(Padding::from(c.margin))
            .width(Length::Fill)
            .height(Length::Fill);
        let side = c.position.unwrap_or(match s.position {
            Position::TopLeft | Position::BottomLeft => Horizontal::Left,
            Position::Top | Position::Bottom => Horizontal::Center,
            Position::TopRight | Position::BottomRight => Horizontal::Right,
        });
        let area = match side {
            Horizontal::Left => area.align_left(Length::Fill),
            Horizontal::Center => area.center_x(Length::Fill),
            Horizontal::Right => area.align_right(Length::Fill),
        };
        let area = match (auto, s.position.is_top()) {
            (false, _) => area,
            (true, true) => area.align_top(Length::Fill),
            (true, false) => area.align_bottom(Length::Fill),
        };
        let backdrop = c.backdrop.unwrap_or(Color::TRANSPARENT);
        // Clique fora do painel fecha.
        mouse_area(area.style(move |_| container::Style { background: Some(backdrop.into()), ..Default::default() }))
            .on_press(Message::CloseCenter)
            .into()
    }

    /// Botão "Não perturbe": com as cores `dnd-*` quando ligado.
    fn dnd_button(&self) -> Element<'_, Message> {
        let s = &self.settings;
        if !self.dnd {
            return action_button_with(&s.center.dnd_text, Some(Message::ToggleDnd), s);
        }
        let (bg, fg, radius) = (s.center.dnd_background, s.center.dnd_foreground, s.action.radius);
        button(text(&s.center.dnd_text).size(s.action.text.size).font(s.action.text.font).shaping(Shaping::Advanced))
            .padding(s.action.padding)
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
        let c = &s.center;
        let n = &e.n;
        let (look, radius, pad) = s.item_card(n.urgency);
        let (frame, accent) = chrome(pad, &look);
        let layout = Layout::compute(n, s, e.icon.is_some(), width, frame, accent);

        let app = if n.app_name.trim().is_empty() { "" } else { n.app_name.as_str() };
        let mut header = row![
            text(app).size(s.app_name.size).font(s.app_name.font).color(s.app_name.color).width(Length::Fill),
            text(history::when(e.received, now)).size(c.time.size).font(c.time.font).color(c.time.color),
        ]
        .spacing(c.item_header_spacing)
        .align_y(Vertical::Center);
        if c.close.show {
            header = header.push(
                button(text("×").size(c.close.size).color(c.close.color).line_height(1.0))
                    .padding([0, 4])
                    .on_press(Message::Remove(n.id))
                    .style(|_, _| button::Style::default()),
            );
        }

        let body = column![header, main_row(s, e.icon.as_ref(), texts(n, s, &layout, look.foreground, false))]
            .spacing(c.item_spacing);
        let card = card(body.into(), &look, radius, pad, None, Length::Shrink);
        mouse_area(card).on_press(Message::ItemClicked(n.id)).into()
    }
}

/// Caixa de um cartão além do conteúdo, por lado: padding e borda; e a largura da faixa de destaque.
fn chrome(pad: Sides, look: &Look) -> (Sides, f32) {
    let bw = look.border_width;
    (Sides { top: pad.top + bw, right: pad.right + bw, bottom: pad.bottom + bw, left: pad.left + bw }, look.accent_width)
}

/// Cartão. Sem faixa, um contêiner só (fundo, sombra e borda). Com faixa, o widget de `accent`
/// mede o corpo e dá à faixa a altura dele (funciona em lista rolável, sem altura fixa).
fn card<'a>(
    content: Element<'a, Message>,
    look: &Look,
    radius: Corners,
    pad: Sides,
    shadow: Option<Shadow>,
    height: Length,
) -> Element<'a, Message> {
    let (_, accent) = chrome(pad, look);
    let bw = look.border_width;
    let (background, edge, width) = (look.background, look.border, look.border_width);
    if accent == 0.0 {
        // Sem faixa, um só contêiner desenha fundo, sombra e borda: é o que o padrão sempre usou, e
        // assim as bordas arredondadas ficam idênticas (camadas separadas mudam o serrilhado).
        let body = container(content).padding(pad).width(Length::Fill).height(height);
        return container(body)
            .padding(bw)
            .width(Length::Fill)
            .height(height)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(background.into()),
                border: Border { color: edge, width, radius: radius.into() },
                shadow: shadow.unwrap_or_default(),
                ..container::Style::default()
            })
            .into();
    }
    let right = look.accent_side == Side::Right;
    let mut inset = Padding::from(Sides {
        top: pad.top + bw,
        right: pad.right + bw,
        bottom: pad.bottom + bw,
        left: pad.left + bw,
    });
    if right {
        inset.right += accent;
    } else {
        inset.left += accent;
    }
    let (top, bottom) = match look.accent_side {
        Side::Left => (radius.top_left, radius.bottom_left),
        Side::Right => (radius.top_right, radius.bottom_right),
    };
    let body = container(content).padding(inset).width(Length::Fill).height(height);
    let strip = accent::Strip { color: look.accent, border: bw, accent, top, bottom, right };
    let style = accent::Style {
        background,
        shadow: shadow.unwrap_or_default(),
        edge,
        edge_width: width,
        radius: radius.into(),
    };
    accent::accented(body.into(), strip, style, Length::Fill, height)
}

/// Ícone e textos lado a lado, na ordem e no alinhamento vertical de `[icon]`.
fn main_row<'a>(s: &Settings, icon: Option<&'a IconHandle>, texts: Element<'a, Message>) -> Element<'a, Message> {
    let size = s.icon.size;
    let picture: Option<Element<'a, Message>> = icon.map(|icon| match icon {
        IconHandle::Svg(h) => Element::from(svg(h.clone()).width(size).height(size)),
        IconHandle::Raster(h) => image(h.clone()).width(size).height(size).border_radius(s.icon.radius).into(),
    });
    let mut main = row![].spacing(s.spacing).align_y(s.icon.align);
    match (picture, s.icon.side) {
        (Some(p), Side::Left) => main = main.push(p).push(texts),
        (Some(p), Side::Right) => main = main.push(texts).push(p),
        (None, _) => main = main.push(texts),
    }
    main.into()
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
            .align_x(style.align)
            .width(Length::Fill)
            .shaping(Shaping::Advanced)
            .wrapping(Wrapping::WordOrGlyph),
    )
    .height(Length::Fixed(height))
    .width(Length::Fill)
    .clip(true)
    .into()
}

fn action_button<'a>(id: u32, key: &str, label_text: &'a str, s: &Settings) -> Element<'a, Message> {
    action_button_with(label_text, Some(Message::Action(id, key.to_string())), s)
}

/// Botão no estilo das ações; sem mensagem fica desativado (esmaecido).
fn action_button_with<'a>(label_text: &'a str, message: Option<Message>, s: &Settings) -> Element<'a, Message> {
    let a = &s.action;
    let (bg, hover, fg, radius) = (a.background, a.hover, a.text.color, a.radius);
    let (edge, width) = (a.border, a.border_width);
    button(text(label_text).size(a.text.size).font(a.text.font).shaping(Shaping::Advanced))
        .padding(a.padding)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: Some((if matches!(status, button::Status::Hovered | button::Status::Pressed) { hover } else { bg }).into()),
            text_color: if status == button::Status::Disabled { fg.scale_alpha(0.4) } else { fg },
            border: match edge {
                Some(color) => Border { color, width, radius: radius.into() },
                None => Border { radius: radius.into(), ..Border::default() },
            },
            ..button::Style::default()
        })
        .into()
}

/// Alturas (em px) de cada parte do cartão, medidas com o mesmo motor de texto do iced.
struct Layout {
    app_name: f32,
    summary: f32,
    body: f32,
    actions: f32,
    total: f32,
}

impl Layout {
    /// `width`: largura externa do cartão (popup ou item da central). `frame`: padding mais borda
    /// por lado; `accent`: largura da faixa de destaque (ocupa a largura do lado dela).
    fn compute(n: &Notification, s: &Settings, has_icon: bool, width: f32, frame: Sides, accent: f32) -> Self {
        let inner = width - frame.horizontal() - accent;
        let text_width = (inner - if has_icon { s.icon.size + s.spacing } else { 0.0 }).max(20.0);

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
        let text_h = app_name + summary + body + s.text_gap * parts.saturating_sub(1) as f32;
        let main_h = if has_icon { text_h.max(s.icon.size) } else { text_h };
        let pad = s.action.padding;
        let actions = if n.button_actions().next().is_some() {
            s.action.text.size * LINE_HEIGHT + pad.vertical()
        } else {
            0.0
        };
        let content = main_h + if actions > 0.0 { s.actions_gap + actions } else { 0.0 };
        let total = content + frame.vertical();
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

/// Altura do cartão do popup em pixels inteiros (`has_icon`: o ícone foi encontrado e carregado).
fn measure(n: &Notification, s: &Settings, has_icon: bool) -> u32 {
    let (frame, accent) = chrome(s.padding, s.look(n.urgency));
    Layout::compute(n, s, has_icon, s.width, frame, accent).total.ceil() as u32
}

/// Fluxo da aparência: relê ao mudar o tema, as cores, o perfil ou o `.conf` dado.
fn appearance(conf: &Option<PathBuf>) -> impl Stream<Item = ()> + use<> {
    rime_core::watch::appearance_changes(conf.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification::Urgency;
    use rime_core::colors::DEFAULT_COLORS;
    use rime_core::{Conf, Palette};

    /// Mede um cartão com faixa sem limite de altura (como nos itens da central, dentro da lista
    /// rolável). Com a faixa de altura `Fill` dentro de uma pilha, ela ficava com altura zero e o
    /// cartão colapsava: os itens sumiam da central. A faixa tem de ter a altura do conteúdo.
    #[test]
    fn cartao_com_faixa_tem_a_altura_do_conteudo() {
        use iced::advanced::layout::Limits;
        use iced::advanced::widget::Tree;

        let mut renderer = iced_renderer::fallback::Renderer::Secondary(iced_tiny_skia::Renderer::new(
            iced::Font::DEFAULT,
            Pixels(16.0),
        ));
        let look = Look {
            background: Color::BLACK,
            border: Color::WHITE,
            border_width: 1.0,
            foreground: Color::WHITE,
            accent_width: 6.0,
            accent: Color::from_rgb(1.0, 0.0, 0.0),
            accent_side: Side::Left,
        };
        let corners = Corners { top_left: 18.0, top_right: 18.0, bottom_right: 18.0, bottom_left: 18.0 };
        let pad = Sides { top: 8.0, right: 8.0, bottom: 8.0, left: 8.0 };
        let content: Element<'_, Message> = iced::widget::column![text("Olá"), text("Um corpo"), text("Mais um")].into();
        let mut el = card(content, &look, corners, pad, None, Length::Shrink);
        let mut tree = Tree::new(&el);
        let limits = Limits::new(Size::ZERO, Size::new(400.0, f32::INFINITY));
        let node = el.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let altura = node.size().height;
        assert!(altura > 40.0, "o cartão colapsou: altura {altura}");
        for filho in node.children() {
            assert!(
                (filho.bounds().height - altura).abs() < 0.5,
                "camada com altura {} em cartão de {altura}",
                filho.bounds().height
            );
        }
        let _ = &mut renderer;
    }

    /// Configuração padrão com o `.conf` dado por cima, sem D-Bus, sem ícones e com o "não
    /// perturbe" desligado.
    fn app_com(max_visible: usize, user: &str) -> App {
        let mut d = rime_core::Diagnostics::new("teste");
        let palette = Palette::from_conf(&Conf::parse(DEFAULT_COLORS, "colors", &mut d), &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse(user, "user", &mut d));
        let mut settings = Settings::from_conf(&conf, &palette, &mut d);
        settings.max_visible = max_visible;
        settings.icons = false;
        App::with_dnd(settings, ServiceOptions { replace: false }, Vec::new(), None, None, false)
    }

    fn nova_app(max_visible: usize) -> App {
        app_com(max_visible, "")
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

    #[test]
    fn altura_padrao_nao_mudou() {
        // Nome do app (11 × 1,3) + resumo (15 × 1,3) + 2 de espaço + 2 × (12 + 1) de moldura.
        let app = nova_app(3);
        assert_eq!(measure(&n(1, "T", None), &app.settings, false), 62);
    }

    #[test]
    fn sombra_aumenta_a_superficie_sem_mexer_na_pilha() {
        let mut app = app_com(3, "[popup]\nshadow = background\nshadow-blur = 16\nshadow-offset = 4 0\n");
        let e = app.extent();
        assert_eq!((e.top, e.bottom, e.left, e.right), (12.0, 20.0, 16.0, 16.0));
        let _ = app.store(n(1, "a", None));
        let _ = app.store(n(2, "a", None));
        let h = app.popups[0].height;
        assert_eq!(app.surface_size(h), (app.settings.width as u32 + 32, h + 32));
        // Margem de cima do primeiro: 12 menos a folga de cima (12); o segundo fica h + gap abaixo.
        let (t0, r0, _, _) = app.margin_at(0);
        let (t1, _, _, _) = app.margin_at(1);
        assert_eq!(t0, 0);
        assert_eq!(r0, 12 - 16);
        assert_eq!(t1 - t0, h as i32 + app.settings.gap as i32);
    }

    #[test]
    fn recarga_recalcula_altura_e_margens_com_popup_aberto() {
        let mut app = nova_app(3);
        let _ = app.store(n(1, "a", None));
        let antes = app.popups[0].height;
        let deadline = app.popups[0].deadline;
        let mut d = rime_core::Diagnostics::new("teste");
        let palette = Palette::from_conf(&Conf::parse(DEFAULT_COLORS, "colors", &mut d), &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        conf.merge(Conf::parse("[popup]\npadding = 30\n[general]\nmargin = 40\n", "u", &mut d));
        let settings = Settings::from_conf(&conf, &palette, &mut d);
        let _ = app.apply(settings);
        assert!(app.popups[0].height > antes);
        assert_eq!(app.popups[0].margin.1, 40);
        assert_eq!(app.popups[0].deadline, deadline, "o tempo de expiração continua");
        assert_eq!(app.popups.len(), 1);
    }

    #[test]
    fn urgencia_critica_com_faixa_e_cor() {
        let app = app_com(3, "[popup.critical]\naccent-width = 6\naccent-color = warning\nforeground = warning\n");
        let mut c = n(1, "a", None);
        c.urgency = Urgency::Critical;
        assert_eq!(app.settings.look(Urgency::Critical).accent_width, 6.0);
        assert_eq!(app.settings.look(Urgency::Normal).accent_width, 0.0);
        let (frame, accent) = chrome(app.settings.padding, app.settings.look(c.urgency));
        assert_eq!((frame.left, accent), (13.0, 6.0));
    }
}
