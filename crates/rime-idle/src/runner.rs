//! Execução dos comandos (`sh -c`) e o registro opcional do que acontece (`--verbose`).

use std::io::Write;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::process::{Child, Command};

static VERBOSE: AtomicBool = AtomicBool::new(false);

pub fn set_verbose(on: bool) {
    VERBOSE.store(on, Ordering::Relaxed);
}

/// Mensagem na saída de erro (sem `eprintln!`, que entra em pânico se ela fechou).
pub fn log(msg: impl std::fmt::Display) {
    let _ = writeln!(std::io::stderr(), "{}: {msg}", crate::PROGRAM);
}

/// Mensagem só com `--verbose`.
pub fn info(msg: impl std::fmt::Display) {
    if VERBOSE.load(Ordering::Relaxed) {
        log(msg);
    }
}

fn spawn(command: &str, what: &str) -> Option<Child> {
    info(format!("{what}: {command}"));
    match Command::new("sh").arg("-c").arg(command).stdin(Stdio::null()).spawn() {
        Ok(child) => Some(child),
        Err(e) => {
            log(format!("{what}: não foi possível executar `{command}`: {e}"));
            None
        }
    }
}

async fn report(mut child: Child, command: String, what: String) {
    match child.wait().await {
        Ok(status) if !status.success() => log(format!("{what}: `{command}` terminou com {status}")),
        Ok(_) => {}
        Err(e) => log(format!("{what}: erro esperando `{command}`: {e}")),
    }
}

/// Executa sem esperar; uma tarefa recolhe o processo quando ele termina.
pub fn run(command: &str, what: &str) {
    if let Some(child) = spawn(command, what) {
        tokio::spawn(report(child, command.to_string(), what.to_string()));
    }
}

/// Executa e espera terminar, até `limit`. Se passar do limite, o comando segue rodando
/// (é recolhido depois) e a função volta.
pub async fn run_wait(command: &str, what: &str, limit: Duration) {
    let Some(child) = spawn(command, what) else { return };
    let task = tokio::spawn(report(child, command.to_string(), what.to_string()));
    if tokio::time::timeout(limit, task).await.is_err() {
        log(format!("{what}: `{command}` ainda não terminou depois de {limit:?}; seguindo sem esperar"));
    }
}
