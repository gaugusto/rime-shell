//! Servidor `org.freedesktop.Notifications` (especificação 1.2) no D-Bus da sessão.
//!
//! O serviço roda dentro de uma `Subscription` do iced: as chamadas viram mensagens para a
//! interface, e a interface emite os sinais (`NotificationClosed`, `ActionInvoked`) pela
//! conexão recebida em [`Event::Ready`].
//!
//! Na mesma conexão fica a interface de controle da central ([`CONTROL_PATH`]), usada por
//! `rime-notify --toggle-center` e afins.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream};
use zbus::object_server::SignalEmitter;
use zbus::OwnedVariant as OwnedValue;
use zbus::{interface, Connection};

use crate::notification::Notification;

pub const BUS_NAME: &str = "org.freedesktop.Notifications";
pub const OBJECT_PATH: &str = "/org/freedesktop/Notifications";
pub const CONTROL_PATH: &str = "/org/rimeshell/Notifications";
pub const CONTROL_INTERFACE: &str = "org.rimeshell.Notifications";

/// Comandos da interface de controle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ToggleCenter,
    OpenCenter,
    CloseCenter,
    ClearHistory,
    ToggleDnd,
    EnableDnd,
    DisableDnd,
}

impl Command {
    /// Opção de linha de comando correspondente.
    pub fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "--toggle-center" => Some(Self::ToggleCenter),
            "--open-center" => Some(Self::OpenCenter),
            "--close-center" => Some(Self::CloseCenter),
            "--clear-history" => Some(Self::ClearHistory),
            "--toggle-dnd" => Some(Self::ToggleDnd),
            "--dnd-on" => Some(Self::EnableDnd),
            "--dnd-off" => Some(Self::DisableDnd),
            _ => None,
        }
    }

    fn method(self) -> &'static str {
        match self {
            Self::ToggleCenter => "ToggleCenter",
            Self::OpenCenter => "OpenCenter",
            Self::CloseCenter => "CloseCenter",
            Self::ClearHistory => "ClearHistory",
            Self::ToggleDnd => "ToggleDnd",
            Self::EnableDnd => "EnableDnd",
            Self::DisableDnd => "DisableDnd",
        }
    }
}

/// Motivos de fechamento (`NotificationClosed`).
#[derive(Debug, Clone, Copy)]
#[repr(u32)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    ClosedByCall = 3,
}

#[derive(Debug, Clone)]
pub enum Event {
    Ready(Connection),
    Failed(String),
    Notify(Box<Notification>),
    Close(u32),
    Command(Command),
}

/// Opções do serviço passadas para a `Subscription` (precisam ser `Hash`).
#[derive(Debug, Clone, Hash)]
pub struct ServiceOptions {
    pub replace: bool,
}

/// Alocador dos ids das notificações.
///
/// O contador começa no segundo atual (segundos desde a época Unix, como `u32`). Assim, depois
/// de um reinício os ids novos ficam acima dos antigos, e um app que ainda guarda um id de
/// antes não substitui a notificação de outro. Os ids também ficam abaixo de `i32::MAX` até
/// 2038, para clientes que leem o id com sinal. Sem relógio válido, começa em 1.
struct Ids(AtomicU32);

impl Ids {
    fn new() -> Self {
        let start = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| u32::try_from(d.as_secs()).ok())
            .filter(|s| *s < i32::MAX as u32)
            .unwrap_or(1);
        Self::starting_at(start)
    }

    fn starting_at(next: u32) -> Self {
        Self(AtomicU32::new(next))
    }

    /// Id da notificação: `replaces_id` se for > 0 (substituição); senão, um id novo.
    ///
    /// Uma substituição empurra o contador para depois do id recebido (sem recuar, porque
    /// `max`). Nunca devolve 0. Quando `replaces_id` é `u32::MAX` não há como passar dele: o
    /// contador fica como está, e o próximo id novo volta para 1 (o contador dá a volta).
    fn allocate(&self, replaces_id: u32) -> u32 {
        if replaces_id > 0 {
            let after = replaces_id.checked_add(1);
            let _ = self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                Some(match after {
                    Some(after) => normalize(cur).max(after),
                    None => cur,
                })
            });
            return replaces_id;
        }
        let old = self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| Some(successor(cur)));
        normalize(old.unwrap_or_else(|v| v))
    }
}

/// Valor que nunca é 0 (0 significa "nova notificação" na especificação).
fn normalize(id: u32) -> u32 {
    if id == 0 { 1 } else { id }
}

/// Próximo id novo depois de `id`, pulando 0 quando o contador dá a volta.
fn successor(id: u32) -> u32 {
    normalize(id).checked_add(1).unwrap_or(1)
}

struct Server {
    ids: Ids,
    tx: mpsc::Sender<Event>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let id = self.ids.allocate(replaces_id);
        let n = Notification::from_dbus(id, app_name, app_icon, summary, body, actions, &hints, expire_timeout);
        let _ = self.tx.clone().send(Event::Notify(Box::new(n))).await;
        id
    }

    async fn close_notification(&self, id: u32) {
        let _ = self.tx.clone().send(Event::Close(id)).await;
    }

    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["actions", "body", "body-markup", "icon-static", "x-canonical-private-synchronous"]
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("rime-notify", "rime-shell", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action_key: &str) -> zbus::Result<()>;
}

struct Control {
    tx: mpsc::Sender<Event>,
}

/// Estado da central para o método `Status`: quantidade << 2 | não perturbe << 1 | aberta.
static STATUS: AtomicU64 = AtomicU64::new(0);

/// Guarda o estado atual da central (chamado pela interface a cada mudança).
pub fn set_status(count: u32, open: bool, dnd: bool) {
    STATUS.store(((count as u64) << 2) | ((dnd as u64) << 1) | open as u64, Ordering::Relaxed);
}

impl Control {
    async fn send(&self, command: Command) {
        let _ = self.tx.clone().send(Event::Command(command)).await;
    }
}

#[interface(name = "org.rimeshell.Notifications")]
impl Control {
    async fn toggle_center(&self) {
        self.send(Command::ToggleCenter).await;
    }

    async fn open_center(&self) {
        self.send(Command::OpenCenter).await;
    }

    async fn close_center(&self) {
        self.send(Command::CloseCenter).await;
    }

    async fn clear_history(&self) {
        self.send(Command::ClearHistory).await;
    }

    async fn toggle_dnd(&self) {
        self.send(Command::ToggleDnd).await;
    }

    async fn enable_dnd(&self) {
        self.send(Command::EnableDnd).await;
    }

    async fn disable_dnd(&self) {
        self.send(Command::DisableDnd).await;
    }

    /// Quantidade de notificações no histórico, se a central está aberta e se o
    /// "não perturbe" está ligado.
    fn status(&self) -> (u32, bool, bool) {
        let v = STATUS.load(Ordering::Relaxed);
        ((v >> 2) as u32, v & 1 == 1, v & 2 == 2)
    }

    /// Mudou o número de notificações no histórico, a central abriu/fechou ou o "não
    /// perturbe" mudou (para um indicador na barra, por exemplo).
    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>, count: u32, open: bool, dnd: bool) -> zbus::Result<()>;
}

/// Fluxo de eventos do serviço; usado com `Subscription::run_with`.
pub fn service(options: &ServiceOptions) -> impl Stream<Item = Event> + use<> {
    let replace = options.replace;
    iced::stream::channel(64, async move |mut output: mpsc::Sender<Event>| {
        let server = Server { ids: Ids::new(), tx: output.clone() };
        let control = Control { tx: output.clone() };
        let result = zbus::connection::Builder::session()
            .name(BUS_NAME)
            .replace_existing_names(replace)
            .allow_name_replacements(true)
            .serve_at(OBJECT_PATH, server)
            .serve_at(CONTROL_PATH, control)
            .build()
            .await;
        match result {
            Ok(conn) => {
                let _ = output.send(Event::Ready(conn.clone())).await;
                // Mantém a conexão viva enquanto o programa rodar.
                std::future::pending::<()>().await;
                drop(conn);
            }
            Err(e) => {
                let msg = match &e {
                    zbus::Error::NameTaken => format!(
                        "outro programa já fornece {BUS_NAME} (desative as notificações dele ou use --replace)"
                    ),
                    _ => format!("não foi possível registrar {BUS_NAME}: {e}"),
                };
                let _ = output.send(Event::Failed(msg)).await;
            }
        }
    })
}

async fn emitter(conn: &Connection) -> zbus::Result<zbus::object_server::InterfaceRef<Server>> {
    conn.object_server().interface::<_, Server>(OBJECT_PATH).await
}

pub async fn emit_closed(conn: Connection, id: u32, reason: CloseReason) {
    if let Ok(iface) = emitter(&conn).await {
        let _ = Server::notification_closed(iface.signal_emitter(), id, reason as u32).await;
    }
}

pub async fn emit_action(conn: Connection, id: u32, key: String) {
    if let Ok(iface) = emitter(&conn).await {
        let _ = Server::action_invoked(iface.signal_emitter(), id, &key).await;
    }
}

pub async fn emit_changed(conn: Connection, count: u32, open: bool, dnd: bool) {
    if let Ok(iface) = conn.object_server().interface::<_, Control>(CONTROL_PATH).await {
        let _ = Control::changed(iface.signal_emitter(), count, open, dnd).await;
    }
}

/// Envia um comando ao rime-notify que está rodando (fora do iced).
pub fn send_command(command: Command) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let conn = Connection::session().await.map_err(|e| format!("sem D-Bus da sessão: {e}"))?;
        conn.call_method(Some(BUS_NAME), CONTROL_PATH, Some(CONTROL_INTERFACE), command.method(), &())
            .await
            .map(drop)
            .map_err(|e| match e {
                zbus::Error::MethodError(name, ..)
                    if name.starts_with("org.freedesktop.DBus.Error.Unknown")
                        || name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" =>
                {
                    "o rime-notify não está rodando (ou outro programa é o servidor de notificações)".to_string()
                }
                e => e.to_string(),
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substituicao_nao_colide_com_id_novo() {
        // Caso reproduzido: Notify com replaces_id=5 e depois três novas recebiam 3, 4 e 5.
        let ids = Ids::starting_at(1);
        assert_eq!(ids.allocate(5), 5);
        assert_eq!([ids.allocate(0), ids.allocate(0), ids.allocate(0)], [6, 7, 8]);
    }

    #[test]
    fn replaces_menor_que_o_contador_nao_recua() {
        let ids = Ids::starting_at(100);
        assert_eq!(ids.allocate(5), 5);
        assert_eq!(ids.allocate(0), 100);
        assert_eq!(ids.allocate(50), 50);
        assert_eq!(ids.allocate(0), 101);
    }

    #[test]
    fn replaces_u32_max() {
        let ids = Ids::starting_at(1);
        assert_eq!(ids.allocate(u32::MAX), u32::MAX);
        // Não há id depois de u32::MAX: o contador continua e nunca devolve 0.
        assert_ne!(ids.allocate(0), 0);
    }

    #[test]
    fn volta_do_contador_sem_zero() {
        let ids = Ids::starting_at(u32::MAX - 1);
        assert_eq!(ids.allocate(0), u32::MAX - 1);
        assert_eq!(ids.allocate(0), u32::MAX);
        assert_eq!(ids.allocate(0), 1);
        assert_eq!(ids.allocate(0), 2);
        assert_eq!(Ids::starting_at(0).allocate(0), 1);
    }

    #[test]
    fn ids_novos_distintos_com_varias_threads() {
        let ids = Ids::starting_at(1000);
        let mut todos: Vec<u32> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    let ids = &ids;
                    s.spawn(move || (0..500).map(|_| ids.allocate(0)).collect::<Vec<_>>())
                })
                .collect();
            handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(todos.len(), 4000);
        assert!(todos.iter().all(|id| *id != 0));
        todos.sort_unstable();
        todos.dedup();
        assert_eq!(todos.len(), 4000);
    }

    #[test]
    fn comeca_no_relogio() {
        let id = Ids::new().allocate(0);
        assert!(id > 1_000_000_000 && id < i32::MAX as u32, "{id}");
    }
}
