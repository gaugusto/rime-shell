//! Integração com o logind (D-Bus do sistema): suspensão e bloqueio de sessão.
//!
//! - Antes de suspender: o rime-idle segura um inibidor `delay` de `sleep`. Ao receber
//!   `PrepareForSleep(true)`, executa `[before-sleep]`, espera terminar e solta o inibidor;
//!   só então o sistema suspende. O logind espera no máximo `InhibitDelayMaxSec`.
//! - Depois de voltar: `PrepareForSleep(false)` executa `[after-sleep]` e pega o inibidor
//!   de novo para a próxima vez.
//! - `loginctl lock-session` (sinal `Lock` da sessão) executa `[lock-session]`.

use std::os::unix::fs::MetadataExt;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::Connection;
use zbus::{OwnedFd, OwnedObjectPath};

use crate::runner;

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait Manager {
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<OwnedFd>;
    fn get_session(&self, id: &str) -> zbus::Result<OwnedObjectPath>;
    fn list_sessions(&self) -> zbus::Result<Vec<(String, u32, String, String, OwnedObjectPath)>>;
    #[zbus(property, name = "InhibitDelayMaxUSec")]
    fn inhibit_delay_max_usec(&self) -> zbus::Result<u64>;
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
}

#[zbus::proxy(interface = "org.freedesktop.login1.Session", default_service = "org.freedesktop.login1")]
trait Session {
    #[zbus(signal)]
    fn lock(&self) -> zbus::Result<()>;
}

#[derive(Debug, Clone)]
pub struct Commands {
    pub before_sleep: Option<String>,
    pub after_sleep: Option<String>,
    pub lock_session: Option<String>,
}

impl Commands {
    pub fn is_empty(&self) -> bool {
        self.before_sleep.is_none() && self.after_sleep.is_none() && self.lock_session.is_none()
    }
}

/// Roda para sempre (ou até o D-Bus falhar). Falhas viram avisos: o resto do rime-idle
/// continua funcionando sem a integração com o logind.
pub async fn run(cmds: Commands) {
    if let Err(e) = run_inner(cmds).await {
        runner::log(format!("logind indisponível ({e}); [before-sleep], [after-sleep] e [lock-session] desativados"));
    }
}

async fn run_inner(cmds: Commands) -> zbus::Result<()> {
    let conn = Connection::system().await?;
    let manager = ManagerProxy::new(&conn).await?;

    let mut tasks = Vec::new();
    if cmds.before_sleep.is_some() || cmds.after_sleep.is_some() {
        let manager = manager.clone();
        let cmds = cmds.clone();
        tasks.push(tokio::spawn(async move {
            if let Err(e) = sleep_loop(manager, cmds).await {
                runner::log(format!("logind: suspensão: {e}"));
            }
        }));
    }
    if let Some(command) = cmds.lock_session.clone() {
        let path = session_path(&manager).await?;
        runner::info(format!("sessão do logind: {}", path.as_str()));
        let session = SessionProxy::builder(&conn).path(path).build().await?;
        tasks.push(tokio::spawn(async move {
            let mut locks = match session.receive_lock().await {
                Ok(s) => s,
                Err(e) => return runner::log(format!("logind: sinal Lock: {e}")),
            };
            while locks.next().await.is_some() {
                runner::run(&command, "lock-session");
            }
        }));
    }
    for t in tasks {
        let _ = t.await;
    }
    Ok(())
}

async fn inhibit(manager: &ManagerProxy<'_>) -> Option<OwnedFd> {
    match manager.inhibit("sleep", crate::PROGRAM, "Executar [before-sleep] antes de suspender", "delay").await {
        Ok(fd) => Some(fd),
        Err(e) => {
            runner::log(format!("logind: não foi possível adiar a suspensão: {e}"));
            None
        }
    }
}

async fn sleep_loop(manager: ManagerProxy<'static>, cmds: Commands) -> zbus::Result<()> {
    // Quanto o logind espera por nós; um pouco menos para soltar a tempo.
    let max = manager.inhibit_delay_max_usec().await.map(Duration::from_micros).unwrap_or(Duration::from_secs(5));
    let limit = max.saturating_sub(Duration::from_millis(250)).max(Duration::from_millis(500));

    let mut signals = manager.receive_prepare_for_sleep().await?;
    let mut lock = if cmds.before_sleep.is_some() { inhibit(&manager).await } else { None };
    while let Some(signal) = signals.next().await {
        let start = signal.args()?.start;
        if start {
            runner::info("o sistema vai suspender");
            if let Some(cmd) = &cmds.before_sleep {
                runner::run_wait(cmd, "before-sleep", limit).await;
            }
            lock = None; // solta o inibidor: a suspensão pode seguir
        } else {
            runner::info("o sistema voltou da suspensão");
            if let Some(cmd) = &cmds.after_sleep {
                runner::run(cmd, "after-sleep");
            }
            if cmds.before_sleep.is_some() && lock.is_none() {
                lock = inhibit(&manager).await;
            }
        }
    }
    drop(lock);
    Ok(())
}

/// Sessão gráfica deste usuário: `$XDG_SESSION_ID` ou, sem ele (ex.: serviço do systemd
/// do usuário), a primeira sessão do usuário que tem um seat.
async fn session_path(manager: &ManagerProxy<'_>) -> zbus::Result<OwnedObjectPath> {
    if let Ok(id) = std::env::var("XDG_SESSION_ID")
        && !id.is_empty()
        && let Ok(path) = manager.get_session(&id).await
    {
        return Ok(path);
    }
    let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(u32::MAX);
    manager
        .list_sessions()
        .await?
        .into_iter()
        .find(|(_, u, _, seat, _)| *u == uid && !seat.is_empty())
        .map(|(_, _, _, _, path)| path)
        .ok_or_else(|| zbus::Error::Failure("nenhuma sessão com seat para este usuário".into()))
}
