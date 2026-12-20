//! Cliente mínimo do IPC do niri (socket em `$NIRI_SOCKET`, uma linha JSON por mensagem).
//!
//! Não usa a crate `niri-ipc` de propósito: ela falha com eventos desconhecidos quando a
//! versão não bate com a do niri. Aqui só os campos usados são lidos e o resto é ignorado.

use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
pub struct Workspace {
    pub id: u64,
    pub idx: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub is_urgent: bool,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub is_focused: bool,
    #[serde(default)]
    pub active_window_id: Option<u64>,
}

/// Estado do niri compartilhado com os módulos.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// Ordenados por monitor e posição.
    pub workspaces: Vec<Workspace>,
    pub connected: bool,
}

impl State {
    /// Monitores que têm workspaces (no niri, todo monitor conectado tem pelo menos um).
    pub fn outputs(&self) -> Vec<String> {
        let mut outputs: Vec<String> = self.workspaces.iter().filter_map(|w| w.output.clone()).collect();
        outputs.sort();
        outputs.dedup();
        outputs
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Workspaces(Vec<Workspace>),
    /// Conexão perdida ou impossível; tenta de novo sozinho.
    Disconnected(String),
}

fn socket_path() -> Result<String, String> {
    std::env::var("NIRI_SOCKET").map_err(|_| "NIRI_SOCKET não definido (a barra precisa rodar dentro do niri)".into())
}

/// Fluxo de eventos do niri, com reconexão automática.
pub fn events() -> impl Stream<Item = Event> {
    iced::stream::channel(16, async |mut out: iced::futures::channel::mpsc::Sender<Event>| {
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
    let path = socket_path()?;
    let mut stream = UnixStream::connect(&path).await.map_err(|e| format!("não conectou em {path}: {e}"))?;
    stream.write_all(b"\"EventStream\"\n").await.map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(stream).lines();

    let mut workspaces: Vec<Workspace> = Vec::new();
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(Value::String(err)) = value.get("Err") {
            return Err(format!("o niri recusou o EventStream: {err}"));
        }
        if apply(&mut workspaces, &value) {
            let mut sorted = workspaces.clone();
            sorted.sort_by(|a, b| (a.output.as_deref(), a.idx).cmp(&(b.output.as_deref(), b.idx)));
            if out.send(Event::Workspaces(sorted)).await.is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Aplica um evento ao estado; devolve se algo mudou.
fn apply(workspaces: &mut Vec<Workspace>, event: &Value) -> bool {
    let Some((name, body)) = event.as_object().and_then(|o| o.iter().next()) else { return false };
    match name.as_str() {
        "WorkspacesChanged" => match body.get("workspaces").cloned().map(serde_json::from_value) {
            Some(Ok(list)) => {
                *workspaces = list;
                true
            }
            _ => false,
        },
        "WorkspaceActivated" => {
            let (Some(id), focused) = (body["id"].as_u64(), body["focused"].as_bool().unwrap_or(false)) else {
                return false;
            };
            let Some(output) = workspaces.iter().find(|w| w.id == id).map(|w| w.output.clone()) else {
                return false;
            };
            for w in workspaces.iter_mut() {
                if w.output == output {
                    w.is_active = w.id == id;
                }
                if focused {
                    w.is_focused = w.id == id;
                }
            }
            true
        }
        "WorkspaceUrgencyChanged" => {
            let (Some(id), Some(urgent)) = (body["id"].as_u64(), body["urgent"].as_bool()) else { return false };
            workspaces.iter_mut().filter(|w| w.id == id).for_each(|w| w.is_urgent = urgent);
            true
        }
        "WorkspaceActiveWindowChanged" => {
            let Some(id) = body["workspace_id"].as_u64() else { return false };
            let window = body["active_window_id"].as_u64();
            workspaces.iter_mut().filter(|w| w.id == id).for_each(|w| w.active_window_id = window);
            true
        }
        _ => false,
    }
}

/// Executa uma ação do niri (ex.: `{"FocusWorkspace":{"reference":{"Id":3}}}`).
pub async fn action(action: Value) {
    let result: Result<(), String> = async {
        let mut stream = UnixStream::connect(socket_path()?).await.map_err(|e| e.to_string())?;
        let request = serde_json::json!({ "Action": action });
        stream.write_all(format!("{request}\n").as_bytes()).await.map_err(|e| e.to_string())?;
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).await.map_err(|e| e.to_string())?;
        match serde_json::from_str::<Value>(&reply) {
            Ok(v) if v.get("Ok").is_some() => Ok(()),
            _ => Err(reply.trim().to_string()),
        }
    }
    .await;
    if let Err(e) = result {
        eprintln!("rime-bar: ação do niri falhou: {e}");
    }
}

pub fn focus_workspace(id: u64) -> Value {
    serde_json::json!({ "FocusWorkspace": { "reference": { "Id": id } } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(id: u64, idx: u32, output: &str, active: bool) -> Workspace {
        Workspace {
            id,
            idx,
            name: None,
            output: Some(output.into()),
            is_urgent: false,
            is_active: active,
            is_focused: false,
            active_window_id: None,
        }
    }

    #[test]
    fn events_update_state() {
        let mut list = Vec::new();
        let changed: Value = serde_json::from_str(
            r#"{"WorkspacesChanged":{"workspaces":[
                {"id":1,"idx":1,"name":null,"output":"DP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":2,"extra":1},
                {"id":3,"idx":2,"name":"web","output":"DP-1","is_urgent":false,"is_active":false,"is_focused":false,"active_window_id":null}]}}"#,
        )
        .unwrap();
        assert!(apply(&mut list, &changed));
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].name.as_deref(), Some("web"));

        let act: Value = serde_json::from_str(r#"{"WorkspaceActivated":{"id":3,"focused":true}}"#).unwrap();
        assert!(apply(&mut list, &act));
        assert!(!list[0].is_active && list[1].is_active && list[1].is_focused && !list[0].is_focused);

        let urgent: Value = serde_json::from_str(r#"{"WorkspaceUrgencyChanged":{"id":1,"urgent":true}}"#).unwrap();
        assert!(apply(&mut list, &urgent));
        assert!(list[0].is_urgent);

        let unknown: Value = serde_json::from_str(r#"{"SomethingNew":{"x":1}}"#).unwrap();
        assert!(!apply(&mut list, &unknown));
    }

    #[test]
    fn activation_only_touches_same_output() {
        let mut list = vec![ws(1, 1, "DP-1", true), ws(2, 1, "DP-2", true), ws(3, 2, "DP-2", false)];
        let act: Value = serde_json::from_str(r#"{"WorkspaceActivated":{"id":3,"focused":false}}"#).unwrap();
        apply(&mut list, &act);
        assert!(list[0].is_active, "DP-1 não muda");
        assert!(!list[1].is_active && list[2].is_active);
        let state = State { workspaces: list, connected: true };
        assert_eq!(state.outputs(), vec!["DP-1".to_string(), "DP-2".to_string()]);
    }
}
