//! Notificações: sino com o número de notificações na central do rime-notify, cortado
//! quando o "não perturbe" está ligado.
//!
//! Fala com o rime-notify pelo D-Bus da sessão (interface `org.rimeshell.Notifications`):
//! lê o estado com `Status`, acompanha o sinal `Changed` e percebe quando o rime-notify
//! sai ou volta (dono do nome `org.freedesktop.Notifications`).

use std::time::Duration;

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::widget::{container, mouse_area, row, svg, text};
use iced::{mouse, Color, Element, Subscription, Task};
use rime_core::reader::Reader;
use zbus::Connection;

use super::{Common, Context};

pub const KEYS: &[&str] = &[
    "icon-size",
    "show-icon",
    "icon-color",
    "icon-position",
    "show-text",
    "spacing",
    "show-zero",
    "unread-foreground",
    "offline-foreground",
    "dnd-foreground",
];

/// Sino desenhado aqui (não depende do tema de ícones); a cor vem do `.conf`.
const BELL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 2.5a1.5 1.5 0 0 0-1.5 1.5v.7A6.5 6.5 0 0 0 5.5 11v4.2l-1.8 2.2V19h16.6v-1.6l-1.8-2.2V11a6.5 6.5 0 0 0-5-6.3V4A1.5 1.5 0 0 0 12 2.5zM9.6 20.2a2.4 2.4 0 0 0 4.8 0z"/></svg>"#;

/// Sino cortado ("não perturbe"): o sino com um vão em volta da barra diagonal.
const BELL_OFF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="m"><rect width="24" height="24" fill="white"/><path d="M3 3L21 21" stroke="black" stroke-width="4.5"/></mask></defs><path mask="url(#m)" d="M12 2.5a1.5 1.5 0 0 0-1.5 1.5v.7A6.5 6.5 0 0 0 5.5 11v4.2l-1.8 2.2V19h16.6v-1.6l-1.8-2.2V11a6.5 6.5 0 0 0-5-6.3V4A1.5 1.5 0 0 0 12 2.5zM9.6 20.2a2.4 2.4 0 0 0 4.8 0z"/><path d="M3.5 3.5L20.5 20.5" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;

const RETRY: Duration = Duration::from_secs(3);

#[zbus::proxy(
    interface = "org.rimeshell.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/rimeshell/Notifications"
)]
trait Center {
    fn toggle_center(&self) -> zbus::Result<()>;
    fn clear_history(&self) -> zbus::Result<()>;
    fn toggle_dnd(&self) -> zbus::Result<()>;
    fn status(&self) -> zbus::Result<(u32, bool, bool)>;
    #[zbus(signal)]
    fn changed(&self, count: u32, open: bool, dnd: bool) -> zbus::Result<()>;
}

/// Estado da central do rime-notify.
#[derive(Debug, Clone, Copy, Default)]
pub struct State {
    pub count: u32,
    pub open: bool,
    pub dnd: bool,
}

impl From<(u32, bool, bool)> for State {
    fn from((count, open, dnd): (u32, bool, bool)) -> Self {
        Self { count, open, dnd }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Connected(Connection),
    /// Estado da central; `None` = o rime-notify não está rodando.
    Status(Option<State>),
}

#[derive(Debug, Clone)]
pub enum Message {
    Bus(Event),
    Toggle,
    Clear,
    ToggleDnd,
}

pub struct Notifications {
    pub common: Common,
    icon: svg::Handle,
    icon_off: svg::Handle,
    icon_size: f32,
    /// Ícone: mostrar, cor (`None` = a do estado) e lado (`true` = à direita do número).
    show_icon: bool,
    icon_color: Option<Color>,
    icon_right: bool,
    /// Número de notificações junto do sino.
    show_text: bool,
    spacing: f32,
    show_zero: bool,
    unread: Color,
    offline: Color,
    dnd: Color,
    conn: Option<Connection>,
    status: Option<State>,
}

impl Notifications {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        Self {
            icon: svg::Handle::from_memory(BELL),
            icon_off: svg::Handle::from_memory(BELL_OFF),
            icon_size: r.length_opt(section, "icon-size").unwrap_or(common.font_size + 3.0).max(6.0),
            show_icon: r.boolean(section, "show-icon", true),
            icon_color: r.color_opt(section, "icon-color").map(Into::into),
            icon_right: r.choice(section, "icon-position", &[("left", false), ("right", true)], false),
            show_text: r.boolean(section, "show-text", true),
            spacing: r.length(section, "spacing", 4.0),
            show_zero: r.boolean(section, "show-zero", false),
            unread: r.color_opt(section, "unread-foreground").map(Into::into).unwrap_or(common.foreground),
            offline: r.color_opt(section, "offline-foreground").map(Into::into).unwrap_or(common.foreground),
            dnd: r.color_opt(section, "dnd-foreground").map(Into::into).unwrap_or(common.foreground),
            common,
            conn: None,
            status: None,
        }
    }

    /// Selecionado enquanto a central do rime-notify está aberta (vale para todas as barras).
    pub fn selected(&self) -> bool {
        self.status.is_some_and(|s| s.open)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Bus(Event::Connected(conn)) => self.conn = Some(conn),
            Message::Bus(Event::Status(status)) => self.status = status,
            Message::Toggle | Message::Clear | Message::ToggleDnd => {
                let (Some(conn), Some(_)) = (self.conn.clone(), self.status) else { return Task::none() };
                return Task::future(async move {
                    let proxy = CenterProxy::new(&conn).await?;
                    match message {
                        Message::Clear => proxy.clear_history().await,
                        Message::ToggleDnd => proxy.toggle_dnd().await,
                        _ => proxy.toggle_center().await,
                    }
                })
                .then(|result: zbus::Result<()>| {
                    if let Err(e) = result {
                        eprintln!("{}: notificações: {e}", crate::PROGRAM);
                    }
                    Task::none()
                });
            }
        }
        Task::none()
    }

    /// Herda a conexão e o estado vivos de `old` (recarga das cores, sem perder o D-Bus).
    pub fn adopt_state(&mut self, old: &Notifications) {
        self.conn = old.conn.clone();
        self.status = old.status;
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let State { count, dnd, .. } = self.status.unwrap_or_default();
        let color = match self.status {
            None => self.offline,
            Some(_) if dnd => self.dnd,
            Some(_) if count > 0 => self.unread,
            Some(_) => ctx.foreground,
        };
        let handle = if dnd { &self.icon_off } else { &self.icon };
        let icon_color = self.icon_color.unwrap_or(color);
        let symbol = self.show_icon.then(|| {
            svg(handle.clone())
                .width(self.icon_size)
                .height(self.icon_size)
                .style(move |_, _| svg::Style { color: Some(icon_color) })
        });
        let number = (self.show_text && self.status.is_some() && (count > 0 || self.show_zero))
            .then(|| text(count.to_string()).size(self.common.font_size).font(ctx.font).color(color));
        let mut content = row![].spacing(self.spacing).align_y(iced::Alignment::Center);
        let parts: Vec<Element<'a, Message>> = match (symbol, number) {
            (Some(i), Some(t)) if self.icon_right => vec![t.into(), i.into()],
            (Some(i), Some(t)) => vec![i.into(), t.into()],
            (Some(i), None) => vec![i.into()],
            (None, Some(t)) => vec![t.into()],
            (None, None) => Vec::new(),
        };
        for part in parts {
            content = content.push(part);
        }
        container(content).padding([0, 2]).into()
    }

    /// Cliques da central (esquerdo: abre/fecha; direito: limpa; meio: "não perturbe"), por cima
    /// da aparência comum. Sem o rime-notify (sem status), não há ações.
    pub fn actions<'a>(&self, element: Element<'a, Message>) -> Element<'a, Message> {
        if self.status.is_some() {
            mouse_area(element)
                .on_press(Message::Toggle)
                .on_right_press(Message::Clear)
                .on_middle_press(Message::ToggleDnd)
                .interaction(mouse::Interaction::Pointer)
                .into()
        } else {
            element
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::run(watch).map(Message::Bus)
    }
}

/// Conecta ao D-Bus da sessão e acompanha a central; tenta de novo se a conexão cair.
fn watch() -> impl Stream<Item = Event> {
    iced::stream::channel(8, async move |mut out: mpsc::Sender<Event>| {
        let mut last_error = None;
        loop {
            if let Err(e) = follow(&mut out).await {
                let e = e.to_string();
                if last_error.as_ref() != Some(&e) {
                    eprintln!("{}: notificações: {e}; tentando de novo…", crate::PROGRAM);
                    last_error = Some(e);
                }
            }
            let _ = out.send(Event::Status(None)).await;
            tokio::time::sleep(RETRY).await;
        }
    })
}

async fn follow(out: &mut mpsc::Sender<Event>) -> zbus::Result<()> {
    let conn = Connection::session().await?;
    let _ = out.send(Event::Connected(conn.clone())).await;
    let proxy = CenterProxy::new(&conn).await?;
    let mut changed = proxy.receive_changed().await?;
    let mut owner = proxy.inner().receive_owner_changed().await?;
    // `Status` falha se não houver rime-notify (ou se outro servidor tiver o nome).
    let _ = out.send(Event::Status(proxy.status().await.ok().map(State::from))).await;
    loop {
        tokio::select! {
            signal = changed.next() => {
                let Some(signal) = signal else { return Ok(()) };
                if let Ok(args) = signal.args() {
                    let state = State { count: args.count, open: args.open, dnd: args.dnd };
                    let _ = out.send(Event::Status(Some(state))).await;
                }
            }
            new_owner = owner.next() => {
                let Some(new_owner) = new_owner else { return Ok(()) };
                let status = match new_owner {
                    // O rime-notify voltou: um instante para ele registrar a interface.
                    Some(_) => {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        proxy.status().await.ok().map(State::from)
                    }
                    None => None,
                };
                let _ = out.send(Event::Status(status)).await;
            }
        }
    }
}
