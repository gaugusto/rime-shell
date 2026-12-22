//! Instância única do rime-power no D-Bus da sessão: o objeto que o rime-power serve no nome
//! `org.rimeshell.Power`. A posse do nome, o envio de `Toggle` e os pedidos recebidos ficam no rime-core
//! (`rime_core::instance`).

use rime_core::instance::{self, Remote, Service};
use tokio::sync::mpsc::UnboundedSender;
use zbus::interface;

/// Nome, caminho e interface que o rime-power registra no D-Bus da sessão.
pub const SERVICE: Service = Service {
    bus_name: "org.rimeshell.Power",
    object_path: "/org/rimeshell/Power",
    interface: "org.rimeshell.Power",
};

/// Objeto servido no caminho `/org/rimeshell/Power`. O `#[interface]` exige o nome literal, por isso
/// precisa ser igual a [`SERVICE`]`.interface`.
pub struct Control {
    tx: UnboundedSender<Remote>,
}

#[interface(name = "org.rimeshell.Power")]
impl Control {
    /// Fecha o menu aberto (ele só existe enquanto está aberto, então é igual a `Close`).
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
