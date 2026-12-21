//! Interface de controle `org.rimeshell.Osd` no D-Bus da sessão, e o cliente que a CLI usa
//! (`rime-osd brightness …`).
//!
//! Cada método de brilho recebe um **alvo** (string, ver [`Target::from_arg`]): `""` é o monitor
//! com foco, `"*"` todos, qualquer outro é o nome da saída (ex.: `DP-2`).
//!
//! - `BrightnessStep(i32 percent, s alvo)`: passo relativo nas saídas do alvo.
//! - `SetBrightness(u32 percent, s alvo)`: valor absoluto nas saídas do alvo.
//! - `Brightness(s alvo) -> u32`: brilho da saída do alvo (`""` e `"*"` usam o foco).
//!
//! Alvo desconhecido ou brilho ainda não lido viram erro devolvido ao cliente.

use std::sync::Mutex;

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream};
use zbus::{interface, Connection};

use crate::brightness::{self, Level, Target};
use crate::niri;

pub const BUS_NAME: &str = "org.rimeshell.Osd";
pub const OBJECT_PATH: &str = "/org/rimeshell/Osd";
pub const INTERFACE: &str = "org.rimeshell.Osd";

/// Brilho de cada saída, atualizado pelo daemon a cada mudança (vazio = ainda não lido).
static LEVELS: Mutex<Vec<Level>> = Mutex::new(Vec::new());

/// Pedido de brilho vindo do D-Bus ou da CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Muda o brilho em `delta` porcentagens nas saídas do alvo.
    Step(i32, Target),
    /// Vai para o valor absoluto (0 a 100) nas saídas do alvo.
    Set(u32, Target),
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

fn current_levels() -> Vec<Level> {
    LEVELS.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Confere o alvo contra o brilho lido; erro com a mensagem para o cliente.
fn check(target: &Target) -> zbus::fdo::Result<()> {
    brightness::choose(&current_levels(), target, None).map(|_| ()).map_err(zbus::fdo::Error::Failed)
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
    async fn brightness_step(&self, delta: i32, target: &str) -> zbus::fdo::Result<()> {
        let target = Target::from_arg(target);
        check(&target)?;
        self.send(Command::Step(delta, target)).await;
        Ok(())
    }

    async fn set_brightness(&self, percent: u32, target: &str) -> zbus::fdo::Result<()> {
        let target = Target::from_arg(target);
        check(&target)?;
        self.send(Command::Set(percent.min(100), target)).await;
        Ok(())
    }

    /// Brilho da saída do alvo, em porcentagem. Para `""` e `"*"`, a do monitor com foco (ou a do
    /// primeiro configurado, se o foco não for um deles). Erro enquanto não foi lido.
    fn brightness(&self, target: &str) -> zbus::fdo::Result<u32> {
        let target = Target::from_arg(target);
        check(&target)?;
        let focused = niri::focused_output();
        brightness::reading(&current_levels(), &target, focused.as_deref())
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

/// Pedido da CLI: muda o brilho, ou lê o valor atual do alvo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Command(Command),
    Get(Target),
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
            Request::Command(Command::Step(delta, target)) => conn
                .call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "BrightnessStep", &(delta, target.to_arg()))
                .await
                .map(|_| None),
            Request::Command(Command::Set(percent, target)) => conn
                .call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "SetBrightness", &(percent, target.to_arg()))
                .await
                .map(|_| None),
            Request::Get(target) => conn
                .call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "Brightness", &(target.to_arg(),))
                .await
                .and_then(|reply| reply.body().deserialize::<u32>().map(Some)),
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
