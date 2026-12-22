//! Instância única do rime-calendar no D-Bus da sessão: o objeto que o rime-calendar serve no nome
//! `org.rimeshell.Calendar`. A posse do nome, o envio de `Toggle` e os pedidos recebidos ficam no rime-core
//! (`rime_core::instance`).

use rime_core::instance::{self, Remote, Service};
use tokio::sync::mpsc::UnboundedSender;
use zbus::interface;

/// Nome, caminho e interface que o rime-calendar registra no D-Bus da sessão.
pub const SERVICE: Service = Service {
    bus_name: "org.rimeshell.Calendar",
    object_path: "/org/rimeshell/Calendar",
    interface: "org.rimeshell.Calendar",
};

/// Objeto servido no caminho `/org/rimeshell/Calendar`. O `#[interface]` exige o nome literal, por isso
/// precisa ser igual a [`SERVICE`]`.interface`.
pub struct Control {
    tx: UnboundedSender<Remote>,
}

#[interface(name = "org.rimeshell.Calendar")]
impl Control {
    /// Fecha o calendário aberto (ele só existe enquanto está aberto, então é igual a `Close`).
    async fn toggle(&self) {
        let _ = self.tx.send(Remote::Toggle);
    }

    async fn close(&self) {
        let _ = self.tx.send(Remote::Close);
    }
}

/// Tenta possuir o nome (ver [`instance::claim`]); o resultado sai por `result`.
pub fn claim(result: std::sync::mpsc::Sender<instance::Claim>, commands: UnboundedSender<Remote>) {
    instance::claim(&SERVICE, Control { tx: commands }, result);
}
