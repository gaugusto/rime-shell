//! Desfoque da imagem de fundo (`[background] blur`): o cálculo está em `rime_core::blur`;
//! aqui ficam a medição de `RIME_LOCK_DEBUG` e a conversão para `Handle` do iced.

use std::io::Write;
use std::path::PathBuf;

use iced::widget::image::Handle;
use rime_core::blur;

use crate::app::debug;

/// [`blur::blurred`] com o tempo gasto registrado em `RIME_LOCK_DEBUG`, já como `Handle`.
pub fn blurred_timed(width: u32, height: u32, rgba: Vec<u8>, blur_px: f32) -> Handle {
    let start = std::time::Instant::now();
    let out = blur::blurred(width, height, rgba, blur_px);
    debug!("desfoque do fundo: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    Handle::from_rgba(out.width, out.height, out.pixels)
}

/// Decodifica `path` e o desfoca numa thread, sem atrasar a abertura do bloqueio (a
/// imagem original pode ser grande, ex.: 5120x2880). Em caso de erro, avisa na saída de
/// erro e devolve `None` (fica só a cor).
pub async fn load_blurred(path: PathBuf, blur_px: f32) -> Option<Handle> {
    match blur::load_blurred(path.clone(), blur_px).await {
        Ok((img, elapsed)) => {
            debug!("desfoque do fundo: {:.1} ms", elapsed.as_secs_f64() * 1000.0);
            Some(Handle::from_rgba(img.width, img.height, img.pixels))
        }
        Err(e) => {
            // Sem eprintln!: ele entra em pânico se a saída de erro fechou (--daemonize).
            let _ = writeln!(std::io::stderr(), "rime-lock: {}: {e}; usando só a cor", path.display());
            None
        }
    }
}
