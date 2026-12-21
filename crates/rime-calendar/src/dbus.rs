//! Instância única pelo D-Bus da sessão.
//!
//! O primeiro rime-calendar possui o nome `org.rimeshell.Calendar` e serve a interface
//! `org.rimeshell.Calendar` em `/org/rimeshell/Calendar`. Um segundo processo que não
//! consegue o nome chama `Toggle` no primeiro e sai. Assim o mesmo atalho do niri abre e
//! fecha o calendário.
//!
//! A conexão fica numa thread própria com um runtime do tokio, para existir antes de a
//! janela ser criada (quem sai por já estar aberto não chega a mostrar nada).

use std::sync::mpsc::Sender as StdSender;
use std::sync::Mutex;

use iced::futures::{SinkExt, Stream};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::{interface, Connection};

pub const BUS_NAME: &str = "org.rimeshell.Calendar";
pub const OBJECT_PATH: &str = "/org/rimeshell/Calendar";
pub const INTERFACE: &str = "org.rimeshell.Calendar";

/// Pedidos vindos de fora do processo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remote {
    Toggle,
    Close,
}

/// Resultado da tentativa de possuir o nome.
#[derive(Debug)]
pub enum Claim {
    /// Este processo é a instância: a janela pode abrir.
    Owned,
    /// Outra instância estava aberta e recebeu `Toggle`: este processo deve sair.
    Forwarded,
    /// Sem D-Bus da sessão: abre sem a alternância (com aviso).
    Unavailable(String),
    /// Havia outra instância, mas `Toggle` falhou.
    Failed(String),
}

/// Pedidos recebidos pelo D-Bus, lidos pela assinatura do iced (ver [`remote_events`]).
static REMOTE: Mutex<Option<UnboundedReceiver<Remote>>> = Mutex::new(None);

struct Control {
    tx: UnboundedSender<Remote>,
}

#[interface(name = "org.rimeshell.Calendar")]
impl Control {
    /// Fecha a instância aberta (o calendário só existe enquanto está aberto, então é igual
    /// a `Close`).
    async fn toggle(&self) {
        let _ = self.tx.send(Remote::Toggle);
    }

    async fn close(&self) {
        let _ = self.tx.send(Remote::Close);
    }
}

/// Tenta possuir o nome e, se não conseguir, pede `Toggle` à instância que o possui. Roda
/// numa thread própria; a conexão só é mantida enquanto o processo viver. O resultado sai
/// por `result`.
pub fn claim(result: StdSender<Claim>, commands: UnboundedSender<Remote>) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = result.send(Claim::Unavailable(e.to_string()));
            return;
        }
    };
    runtime.block_on(async move {
        match Connection::session().await {
            Err(e) => {
                let _ = result.send(Claim::Unavailable(e.to_string()));
            }
            Ok(conn) => possess_or_forward(conn, result, commands).await,
        }
    });
}

/// Com a conexão aberta: serve a interface e pede o nome sem fila (`DO_NOT_QUEUE`). Se o
/// nome for nosso, avisa `main` e mantém a conexão viva até o fim do processo; senão, chama
/// `Toggle` na instância que o possui.
async fn possess_or_forward(conn: Connection, result: StdSender<Claim>, commands: UnboundedSender<Remote>) {
    // Não usa `Builder::name`: ele pede o nome na fila, e a construção dava certo mesmo com
    // outra instância aberta. Aqui o pedido é explícito e sem fila.
    if let Err(e) = conn.object_server().at(OBJECT_PATH, Control { tx: commands }).await {
        let _ = result.send(Claim::Unavailable(format!("não consegui servir {OBJECT_PATH}: {e}")));
        return;
    }
    let reply = conn.request_name_with_flags(BUS_NAME, RequestNameFlags::DO_NOT_QUEUE).await;
    match reply {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
            let _ = result.send(Claim::Owned);
            // Mantém a conexão (e a interface) vivas enquanto o calendário estiver aberto.
            std::future::pending::<()>().await;
        }
        // Com DO_NOT_QUEUE, o nome ocupado pode vir como resposta ou como erro `NameTaken`.
        Ok(_) | Err(zbus::Error::NameTaken) => {
            let outcome =
                match conn.call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "Toggle", &()).await {
                    Ok(_) => Claim::Forwarded,
                    Err(e) => Claim::Failed(format!("não consegui fechar a instância aberta: {e}")),
                };
            let _ = result.send(outcome);
        }
        Err(e) => {
            let _ = result.send(Claim::Unavailable(format!("não consegui pedir o nome {BUS_NAME}: {e}")));
        }
    }
}

/// Guarda o receptor dos pedidos (criado em `main`, com o `tx` entregue a [`claim`]) para a
/// assinatura do iced. Só faz sentido quando este processo possui o nome.
pub fn keep_receiver(rx: UnboundedReceiver<Remote>) {
    *REMOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
}

/// Assinatura do iced: entrega os pedidos recebidos pelo D-Bus. Sem instância possuída (sem
/// D-Bus), fica sem eventos.
pub fn remote_events() -> impl Stream<Item = Remote> + use<> {
    iced::stream::channel(8, async move |mut out: iced::futures::channel::mpsc::Sender<Remote>| {
        let rx = REMOTE.lock().unwrap_or_else(|e| e.into_inner()).take();
        match rx {
            Some(mut rx) => {
                while let Some(cmd) = rx.recv().await {
                    if out.send(cmd).await.is_err() {
                        return;
                    }
                }
            }
            None => std::future::pending::<()>().await,
        }
    })
}
