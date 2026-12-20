//! Monitores do niri, pelo IPC (`$NIRI_SOCKET`, uma linha JSON por mensagem).
//!
//! Como no rime-bar: os monitores saem da lista de workspaces (todo monitor conectado
//! tem pelo menos um), que o EventStream manda de novo quando algo muda. O tamanho de
//! cada monitor não vem nos eventos: a cada mudança, é pedido numa conexão à parte
//! (`"Outputs"`).

use std::collections::HashMap;
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Nomes dos monitores, em ordem, e o tamanho físico (largura, altura em pixels) dos
    /// que o informam.
    Outputs(Vec<String>, HashMap<String, (u32, u32)>),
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
            // Sem o tamanho, só deixa de gerar a cópia para o rime-lock.
            let sizes = output_sizes(&path).await.unwrap_or_default();
            if out.send(Event::Outputs(outputs, sizes)).await.is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Pede ao niri a lista de monitores e devolve o tamanho físico de cada um.
async fn output_sizes(path: &str) -> Result<HashMap<String, (u32, u32)>, String> {
    let mut stream = UnixStream::connect(path).await.map_err(|e| e.to_string())?;
    stream.write_all(b"\"Outputs\"\n").await.map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).await.map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    sizes_from(&value).ok_or_else(|| "resposta inesperada ao pedir os monitores".to_string())
}

/// Tamanho físico (lógico × escala) de cada monitor da resposta a `"Outputs"`. Monitores
/// sem `logical` (desligados) ficam de fora.
fn sizes_from(reply: &Value) -> Option<HashMap<String, (u32, u32)>> {
    let outputs = reply.get("Ok")?.get("Outputs")?.as_object()?;
    Some(
        outputs
            .iter()
            .filter_map(|(name, o)| {
                let logical = o.get("logical")?;
                let scale = logical.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
                let w = logical.get("width")?.as_f64()? * scale;
                let h = logical.get("height")?.as_f64()? * scale;
                (w >= 1.0 && h >= 1.0).then(|| (name.clone(), (w.round() as u32, h.round() as u32)))
            })
            .collect(),
    )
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

    #[test]
    fn parse_sizes() {
        let reply: Value = serde_json::from_str(
            r#"{"Ok":{"Outputs":{
                "DP-1":{"name":"DP-1","logical":{"x":0,"y":0,"width":3440,"height":1440,"scale":1.0,"transform":"Normal"}},
                "DP-2":{"name":"DP-2","logical":{"x":0,"y":0,"width":1707,"height":960,"scale":1.5,"transform":"Normal"}},
                "HDMI-A-1":{"name":"HDMI-A-1","logical":null}
            }}}"#,
        )
        .unwrap();
        let sizes = sizes_from(&reply).unwrap();
        assert_eq!(sizes.len(), 2);
        assert_eq!(sizes["DP-1"], (3440, 1440));
        assert_eq!(sizes["DP-2"], (2561, 1440));
        let err: Value = serde_json::from_str(r#"{"Err":"falhou"}"#).unwrap();
        assert_eq!(sizes_from(&err), None);
    }
}
