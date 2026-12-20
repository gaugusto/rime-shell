//! Monitores do niri, pelo IPC (`$NIRI_SOCKET`, uma linha JSON por mensagem).
//!
//! Como no rime-bar: os monitores saem da lista de workspaces (todo monitor conectado
//! tem pelo menos um), que o EventStream manda de novo quando algo muda.

use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Nomes dos monitores, em ordem.
    Outputs(Vec<String>),
    /// Conexão perdida ou impossível; tenta de novo sozinho.
    Disconnected(String),
}

pub fn events() -> impl Stream<Item = Event> {
    iced::stream::channel(8, async |mut out: iced::futures::channel::mpsc::Sender<Event>| {
        loop {
            let error = match listen(&mut out).await {
                Ok(()) => "o niri fechou a conexão".to_string(),
                Err(e) => e,
            };
            let _ = out.send(Event::Disconnected(error)).await;
            tokio::time::sleep(RETRY).await;
        }
    })
}

async fn listen(out: &mut iced::futures::channel::mpsc::Sender<Event>) -> Result<(), String> {
    let path = std::env::var("NIRI_SOCKET")
        .map_err(|_| "NIRI_SOCKET não definido (o rime-bg precisa rodar dentro do niri)".to_string())?;
    let mut stream = UnixStream::connect(&path).await.map_err(|e| format!("não conectou em {path}: {e}"))?;
    stream.write_all(b"\"EventStream\"\n").await.map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(stream).lines();
    let mut last: Option<Vec<String>> = None;
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(Value::String(err)) = value.get("Err") {
            return Err(format!("o niri recusou o EventStream: {err}"));
        }
        if let Some(outputs) = outputs_from(&value)
            && last.as_ref() != Some(&outputs)
        {
            last = Some(outputs.clone());
            if out.send(Event::Outputs(outputs)).await.is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Monitores de um evento `WorkspacesChanged`; `None` para os outros eventos.
fn outputs_from(event: &Value) -> Option<Vec<String>> {
    let list = event.get("WorkspacesChanged")?.get("workspaces")?.as_array()?;
    let mut outputs: Vec<String> = list.iter().filter_map(|w| w.get("output")?.as_str().map(String::from)).collect();
    outputs.sort();
    outputs.dedup();
    Some(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_outputs() {
        let ev: Value = serde_json::from_str(
            r#"{"WorkspacesChanged":{"workspaces":[{"id":1,"output":"DP-2"},{"id":2,"output":"DP-1"},{"id":3,"output":"DP-2"},{"id":4,"output":null}]}}"#,
        )
        .unwrap();
        assert_eq!(outputs_from(&ev), Some(vec!["DP-1".to_string(), "DP-2".to_string()]));
        let other: Value = serde_json::from_str(r#"{"WorkspaceActivated":{"id":1,"focused":true}}"#).unwrap();
        assert_eq!(outputs_from(&other), None);
    }
}
