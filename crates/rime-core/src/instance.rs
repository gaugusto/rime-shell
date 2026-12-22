//! Instância única pelo D-Bus da sessão (feature `instance`).
//!
//! O primeiro processo possui o nome do serviço (ex.: `org.rimeshell.Calendar`) e serve um
//! objeto com os métodos `Toggle` e `Close`. Um segundo processo que não consegue o nome chama
//! `Toggle` no primeiro e sai. Assim o mesmo atalho do niri abre e fecha o programa.
//!
//! Cada programa mantém um `dbus.rs` pequeno com as constantes do serviço e o seu objeto
//! (o `#[interface]` do zbus exige o nome da interface como literal). Este módulo faz o resto:
//! [`claim`] pede o nome sem fila, [`Remote`] são os pedidos recebidos, e [`remote_events`] os
//! entrega à assinatura do iced.
//!
//! A conexão fica numa thread própria com um runtime do tokio, para existir antes de a janela
//! ser criada (quem sai por já estar aberto não chega a mostrar nada).

use std::sync::Mutex;
use std::sync::mpsc::Sender as StdSender;

use iced::futures::{SinkExt, Stream};
use tokio::sync::mpsc::UnboundedReceiver;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::object_server::Interface;
use zbus::Connection;

/// Onde o programa se registra no D-Bus. `interface` deve ser o mesmo nome do
/// `#[interface(name = ...)]` do objeto.
pub struct Service {
    pub bus_name: &'static str,
    pub object_path: &'static str,
    pub interface: &'static str,
}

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

/// Tenta possuir `service` no D-Bus da sessão, servindo `control` no caminho do objeto. Se o
/// nome já tiver dono, pede `Toggle` a ele. Bloqueia a thread enquanto o processo viver, se
/// este processo for a instância (a conexão fica viva). O resultado sai por `result`.
///
/// Chame numa thread própria: `main` espera o resultado por `result` antes de abrir a janela.
pub fn claim<I>(service: &'static Service, control: I, result: StdSender<Claim>)
where
    I: Interface,
{
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = result.send(Claim::Unavailable(e.to_string()));
            return;
        }
    };
    runtime.block_on(async move {
        if let Some(_conn) = possess_or_forward(Connection::session().await, service, control, &result).await {
            // Mantém a conexão (e a interface) vivas enquanto o programa estiver aberto.
            std::future::pending::<()>().await;
        }
    });
}

/// Com a conexão aberta: serve o objeto e pede o nome sem fila (`DO_NOT_QUEUE`). Se o nome for
/// nosso, avisa por `result` e devolve a conexão, que o chamador deve manter viva. Senão, chama
/// `Toggle` na instância que o possui e devolve `None`.
async fn possess_or_forward<I>(
    conn: zbus::Result<Connection>,
    service: &'static Service,
    control: I,
    result: &StdSender<Claim>,
) -> Option<Connection>
where
    I: Interface,
{
    let conn = match conn {
        Ok(conn) => conn,
        Err(e) => {
            let _ = result.send(Claim::Unavailable(e.to_string()));
            return None;
        }
    };
    // Não usa `Builder::name`: ele pede o nome na fila, e a construção dava certo mesmo com
    // outra instância aberta. Aqui o pedido é explícito e sem fila.
    if let Err(e) = conn.object_server().at(service.object_path, control).await {
        let _ = result.send(Claim::Unavailable(format!("não consegui servir {}: {e}", service.object_path)));
        return None;
    }
    let reply = conn.request_name_with_flags(service.bus_name, RequestNameFlags::DO_NOT_QUEUE).await;
    match reply {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
            let _ = result.send(Claim::Owned);
            Some(conn)
        }
        // Com DO_NOT_QUEUE, o nome ocupado pode vir como resposta ou como erro `NameTaken`.
        Ok(_) | Err(zbus::Error::NameTaken) => {
            let outcome = match conn
                .call_method(Some(service.bus_name), service.object_path, Some(service.interface), "Toggle", &())
                .await
            {
                Ok(_) => Claim::Forwarded,
                Err(e) => Claim::Failed(format!("não consegui fechar a instância aberta: {e}")),
            };
            let _ = result.send(outcome);
            None
        }
        Err(e) => {
            let _ = result.send(Claim::Unavailable(format!("não consegui pedir o nome {}: {e}", service.bus_name)));
            None
        }
    }
}

/// Guarda o receptor dos pedidos para a assinatura do iced. Só faz sentido quando este processo
/// possui o nome; o `tx` correspondente é o que o objeto do programa recebe em `new`.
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

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, ChildStdout, Command, Stdio};
    use std::time::Duration;

    use super::*;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

    const TEST_SERVICE: Service = Service {
        bus_name: "org.rimeshell.CoreTest",
        object_path: "/org/rimeshell/CoreTest",
        interface: "org.rimeshell.CoreTest",
    };

    struct TestControl {
        tx: UnboundedSender<Remote>,
    }

    #[zbus::interface(name = "org.rimeshell.CoreTest")]
    impl TestControl {
        async fn toggle(&self) {
            let _ = self.tx.send(Remote::Toggle);
        }
    }

    /// `dbus-daemon` próprio do teste; é encerrado ao sair do escopo.
    struct PrivateBus {
        child: Child,
        _stdout: BufReader<ChildStdout>,
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    /// Inicia um barramento de sessão isolado e devolve o endereço. `None` se o
    /// `dbus-daemon` não existir (o teste é pulado).
    fn private_bus() -> Option<(PrivateBus, String)> {
        let mut child = match Command::new("dbus-daemon")
            .args(["--session", "--print-address", "--nofork"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(e) => {
                eprintln!("aviso: dbus-daemon indisponível ({e}); teste do barramento pulado");
                return None;
            }
        };
        let mut stdout = BufReader::new(child.stdout.take()?);
        let mut address = String::new();
        stdout.read_line(&mut address).ok()?;
        let address = address.trim().to_string();
        if address.is_empty() {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("aviso: dbus-daemon não informou o endereço; teste do barramento pulado");
            return None;
        }
        Some((PrivateBus { child, _stdout: stdout }, address))
    }

    async fn connect(address: &str) -> zbus::Result<Connection> {
        zbus::connection::Builder::address(address).build().await
    }

    fn outcome(rrx: &std::sync::mpsc::Receiver<Claim>) -> Claim {
        rrx.try_recv().expect("claim não respondeu")
    }

    #[test]
    fn sem_barramento_fica_unavailable() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let (tx, _rx) = unbounded_channel();
            let (rtx, rrx) = std::sync::mpsc::channel();
            let conn = connect("unix:path=/nonexistent/rime-core-teste").await;
            let kept = possess_or_forward(conn, &TEST_SERVICE, TestControl { tx }, &rtx).await;
            assert!(kept.is_none());
            assert!(matches!(outcome(&rrx), Claim::Unavailable(_)));
        });
    }

    #[test]
    fn primeiro_dono_recebe_toggle_do_segundo() {
        let Some((_bus, address)) = private_bus() else { return };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            // Primeiro processo: possui o nome.
            let (tx1, mut rx1) = unbounded_channel();
            let (rtx1, rrx1) = std::sync::mpsc::channel();
            let first = possess_or_forward(connect(&address).await, &TEST_SERVICE, TestControl { tx: tx1 }, &rtx1)
                .await;
            assert!(matches!(outcome(&rrx1), Claim::Owned));
            assert!(first.is_some(), "o dono precisa manter a conexão");

            // Segundo processo: o nome já tem dono, então pede Toggle e não fica.
            let (tx2, _rx2) = unbounded_channel();
            let (rtx2, rrx2) = std::sync::mpsc::channel();
            let second = possess_or_forward(connect(&address).await, &TEST_SERVICE, TestControl { tx: tx2 }, &rtx2)
                .await;
            assert!(second.is_none());
            assert!(matches!(outcome(&rrx2), Claim::Forwarded));

            // O primeiro recebeu o Toggle pelo objeto dele.
            let got = tokio::time::timeout(Duration::from_secs(5), rx1.recv()).await;
            assert_eq!(got.expect("Toggle não chegou ao dono"), Some(Remote::Toggle));
            drop(first);
        });
    }
}
