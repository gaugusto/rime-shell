//! Comandos disparados por clique (`right-click`, `left-click`): rodam por `sh -c`, desanexados.

use std::process::Stdio;

/// Roda `command` por `sh -c`, sem esperar por ele na barra e sem deixar processo zumbi.
/// `quem` identifica o módulo nas mensagens de erro (ex.: `áudio`).
pub fn detached(command: &str, quem: &'static str) {
    let command = command.to_string();
    let spawned = std::thread::Builder::new().name("rime-bar-comando".into()).spawn(move || {
        let child = std::process::Command::new("sh")
            .arg("-c")
            .arg(&command)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(e) => eprintln!("{}: {quem}: não foi possível rodar {command}: {e}", crate::PROGRAM),
        }
    });
    if let Err(e) = spawned {
        eprintln!("{}: {quem}: não foi possível criar a thread: {e}", crate::PROGRAM);
    }
}
