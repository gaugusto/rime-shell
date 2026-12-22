//! Monitor focado, pelo IPC do niri (socket em `$NIRI_SOCKET`, pedido `"FocusedOutput"`).
//!
//! Uma consulta só, síncrona e com prazo curto. Usada pelo rime-power (a imagem do menu) e pelo
//! rime-osd (o alvo do brilho e o monitor do OSD). Se o niri não responder, devolve `None`: quem
//! chama cai no comportamento sem foco (o primeiro monitor).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(1);

/// Nome do monitor focado (ex.: `DP-1`), ou `None` se não houver niri ou não houver foco.
pub fn focused_output() -> Option<String> {
    let path = std::env::var_os("NIRI_SOCKET")?;
    let mut stream = UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    stream.write_all(b"\"FocusedOutput\"\n").ok()?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).ok()?;
    parse_focused_output(&reply)
}

/// Interpreta a resposta `{"Ok":{"FocusedOutput":{"name":...}}}` (ou `null` sem foco).
fn parse_focused_output(reply: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(reply).ok()?;
    value.get("Ok")?.get("FocusedOutput")?.get("name")?.as_str().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_output_name() {
        let reply = r#"{"Ok":{"FocusedOutput":{"name":"DP-2","make":"x","logical":null}}}"#;
        assert_eq!(parse_focused_output(reply).as_deref(), Some("DP-2"));
    }

    #[test]
    fn no_focus_or_error_is_none() {
        assert_eq!(parse_focused_output(r#"{"Ok":{"FocusedOutput":null}}"#), None);
        assert_eq!(parse_focused_output(r#"{"Err":"algo deu errado"}"#), None);
        assert_eq!(parse_focused_output("não é json"), None);
    }
}
