//! Interface de controle `org.rimeshell.Osd` no D-Bus da sessão, e o cliente que a CLI usa
//! (`rime-osd brightness …`).
//!
//! Métodos: `BrightnessStep(i32)` (passo relativo, aplicado a cada monitor sobre o próprio valor),
//! `SetBrightness(u32)` (valor absoluto, igual para todos) e `Brightness() -> u32` (valor do
//! monitor com foco; erro enquanto o brilho não foi lido).

use std::sync::Mutex;

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream};
use zbus::{interface, Connection};

use crate::brightness::{self, Level};
use crate::niri;

pub const BUS_NAME: &str = "org.rimeshell.Osd";
pub const OBJECT_PATH: &str = "/org/rimeshell/Osd";
pub const INTERFACE: &str = "org.rimeshell.Osd";

/// Brilho de cada saída, atualizado pelo daemon a cada mudança (vazio = ainda não lido).
static LEVELS: Mutex<Vec<Level>> = Mutex::new(Vec::new());

/// Pedido vindo do D-Bus ou da CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Muda o brilho em `delta` porcentagens.
    Step(i32),
    /// Vai para o valor absoluto (0 a 100).
    Set(u32),
}

/// O que o serviço manda para o daemon.
#[derive(Debug, Clone)]
pub enum Event {
    Command(Command),
    /// Não foi possível registrar o nome (outro rime-osd já está rodando, por exemplo).
    Failed(String),
}

/// Guarda o brilho de cada saída (vazio = ainda não lido).
pub fn set_brightness_state(levels: &[Level]) {
    if let Ok(mut state) = LEVELS.lock() {
        *state = levels.to_vec();
    }
}

struct Control {
    tx: mpsc::Sender<Event>,
}

impl Control {
    async fn send(&self, command: Command) {
        let _ = self.tx.clone().send(Event::Command(command)).await;
    }
}

#[interface(name = "org.rimeshell.Osd")]
impl Control {
    async fn brightness_step(&self, delta: i32) {
        self.send(Command::Step(delta)).await;
    }

    async fn set_brightness(&self, percent: u32) {
        self.send(Command::Set(percent.min(100))).await;
    }

    /// Brilho do monitor com foco (ou do primeiro configurado), em porcentagem. Erro enquanto os
    /// monitores não foram lidos.
    fn brightness(&self) -> zbus::fdo::Result<u32> {
        let levels = LEVELS.lock().map(|s| s.clone()).unwrap_or_default();
        brightness::display_value(&levels, niri::focused_output().as_deref())
            .ok_or_else(|| zbus::fdo::Error::Failed("o brilho ainda não foi lido dos monitores".into()))
    }
}

/// Fluxo do serviço (usado com `Subscription::run`): registra o nome e atende os métodos.
pub fn service() -> impl Stream<Item = Event> {
    iced::stream::channel(16, async move |mut output: mpsc::Sender<Event>| {
        let control = Control { tx: output.clone() };
        let built = zbus::connection::Builder::session()
            .name(BUS_NAME)
            .serve_at(OBJECT_PATH, control)
            .build()
            .await;
        match built {
            // Mantém a conexão viva enquanto o programa rodar.
            Ok(conn) => {
                std::future::pending::<()>().await;
                drop(conn);
            }
            Err(zbus::Error::NameTaken) => {
                let _ = output.send(Event::Failed(format!("{BUS_NAME} já é usado por outro rime-osd"))).await;
            }
            Err(e) => {
                let _ = output.send(Event::Failed(format!("não foi possível registrar {BUS_NAME}: {e}"))).await;
            }
        }
    })
}

/// Pedido da CLI: ou muda o brilho, ou lê o valor atual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Command(Command),
    Get,
}

/// Envia o pedido ao daemon que está rodando. `Ok(Some(v))` para `Get`. Não faz DDC.
pub fn call(request: Request) -> Result<Option<u32>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let conn = Connection::session().await.map_err(|e| format!("sem D-Bus da sessão: {e}"))?;
        let outcome = match request {
            Request::Command(Command::Step(delta)) => {
                conn.call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "BrightnessStep", &(delta,))
                    .await
                    .map(|_| None)
            }
            Request::Command(Command::Set(percent)) => {
                conn.call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "SetBrightness", &(percent,))
                    .await
                    .map(|_| None)
            }
            Request::Get => match conn.call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "Brightness", &()).await
            {
                Ok(reply) => reply.body().deserialize::<u32>().map(Some),
                Err(e) => Err(e),
            },
        };
        outcome.map_err(|e| match e {
            zbus::Error::MethodError(name, ..)
                if name.starts_with("org.freedesktop.DBus.Error.Unknown")
                    || name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" =>
            {
                "o rime-osd não está rodando".to_string()
            }
            zbus::Error::MethodError(_, Some(text), _) => text,
            e => e.to_string(),
        })
    })
}
