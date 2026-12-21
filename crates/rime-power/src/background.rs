//! Imagem de fundo do menu: decodificada e desfocada como no rime-lock (`[background] blur`).
//!
//! Com a cópia pronta do rime-bg (`lock.rgba`, que serve só ao primeiro monitor), a imagem
//! aparece já no primeiro quadro. Senão, o menu abre com a cor e troca pela imagem desfocada
//! quando uma thread termina (veja [`load`]).

use std::path::PathBuf;

use iced::widget::image::Handle;
use rime_core::blur;

use crate::PROGRAM;

/// Imagem para o primeiro quadro, e o caminho a carregar depois (se a cópia não servir).
/// Com `blur` zero, a imagem é lida pelo iced ao desenhar, sem desfoque (como o rime-lock).
pub fn initial(source: Option<PathBuf>, blur_px: f32) -> (Option<Handle>, Option<PathBuf>) {
    let Some(path) = source else { return (None, None) };
    if blur_px <= 0.0 {
        return (Some(Handle::from_path(&path)), None);
    }
    match rime_core::wallpaper::read_lock_cache(&path) {
        Some((w, h, rgba)) => {
            let out = blur::blurred(w, h, rgba, blur_px);
            (Some(Handle::from_rgba(out.width, out.height, out.pixels)), None)
        }
        None => (None, Some(path)),
    }
}

/// Decodifica e desfoca `path` numa thread. Em caso de erro, avisa e fica só a cor.
pub async fn load(path: PathBuf, blur_px: f32) -> Option<Handle> {
    match blur::load_blurred(path.clone(), blur_px).await {
        Ok((img, _elapsed)) => Some(Handle::from_rgba(img.width, img.height, img.pixels)),
        Err(e) => {
            eprintln!("{PROGRAM}: {}: {e}; usando só a cor", path.display());
            None
        }
    }
}
