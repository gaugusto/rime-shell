//! Inatividade pelo protocolo ext-idle-notify-v1: uma notificação por etapa.
//!
//! O compositor avisa `idled` quando passa o tempo da etapa sem uso e `resumed` quando o
//! usuário volta. A conexão roda numa thread própria e manda os eventos por um canal.

use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1, ext_idle_notifier_v1};

use ext_idle_notification_v1::ExtIdleNotificationV1 as Notification;
use ext_idle_notifier_v1::ExtIdleNotifierV1 as Notifier;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A etapa de índice dado atingiu o tempo sem uso.
    Idle(usize),
    /// O usuário voltou depois de a etapa ter disparado.
    Resumed(usize),
    /// A conexão com o compositor acabou.
    Gone(String),
}

struct State {
    seat: Option<wl_seat::WlSeat>,
    notifier: Option<(Notifier, u32)>,
    tx: UnboundedSender<Event>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => state.seat = Some(registry.bind(name, 1, qh, ())),
                "ext_idle_notifier_v1" => {
                    let v = version.min(2);
                    state.notifier = Some((registry.bind(name, v, qh, ()), v));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Notifier, ()> for State {
    fn event(_: &mut Self, _: &Notifier, _: ext_idle_notifier_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Notification, usize> for State {
    fn event(
        state: &mut Self,
        _: &Notification,
        event: ext_idle_notification_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let ev = match event {
            ext_idle_notification_v1::Event::Idled => Event::Idle(*index),
            ext_idle_notification_v1::Event::Resumed => Event::Resumed(*index),
            _ => return,
        };
        let _ = state.tx.send(ev);
    }
}

/// O que a conexão conseguiu montar, para o `main` avisar.
pub struct Setup {
    /// `false` quando o usuário pediu para ignorar inibidores mas o compositor só tem a
    /// versão 1 do protocolo (que sempre os respeita).
    pub inhibitors_as_requested: bool,
}

/// Conecta, cria as notificações e deixa uma thread despachando os eventos.
pub fn start(afters: &[Duration], respect_inhibitors: bool, tx: UnboundedSender<Event>) -> Result<Setup, String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("sem conexão com o compositor Wayland: {e}"))?;
    let mut queue: EventQueue<State> = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut state = State { seat: None, notifier: None, tx: tx.clone() };
    queue.roundtrip(&mut state).map_err(|e| format!("erro do Wayland: {e}"))?;

    let seat = state.seat.clone().ok_or("o compositor não informou nenhum seat")?;
    let (notifier, version) = state
        .notifier
        .clone()
        .ok_or("o compositor não tem o protocolo ext-idle-notify-v1")?;
    let use_input_only = !respect_inhibitors && version >= 2;
    for (i, after) in afters.iter().enumerate() {
        let ms = after.as_millis().min(u32::MAX as u128) as u32;
        if use_input_only {
            notifier.get_input_idle_notification(ms, &seat, &qh, i);
        } else {
            notifier.get_idle_notification(ms, &seat, &qh, i);
        }
    }
    queue.roundtrip(&mut state).map_err(|e| format!("erro do Wayland: {e}"))?;

    std::thread::Builder::new()
        .name("wayland".into())
        .spawn(move || {
            let reason = loop {
                if let Err(e) = queue.blocking_dispatch(&mut state) {
                    break e.to_string();
                }
            };
            let _ = tx.send(Event::Gone(reason));
        })
        .map_err(|e| format!("não foi possível criar a thread do Wayland: {e}"))?;

    Ok(Setup { inhibitors_as_requested: respect_inhibitors || use_input_only })
}
