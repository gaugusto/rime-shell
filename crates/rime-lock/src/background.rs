//! Desfoque da imagem de fundo (`[background] blur`).

use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use iced::widget::image::Handle;
use image::RgbaImage;
use image::imageops::{self, FilterType};

use crate::app::debug;

/// Fator de redução antes do desfoque, em cada dimensão.
const SCALE: u32 = 4;

/// Desfoca a imagem RGBA `width`x`height` com raio `blur`, em pixels da tela.
///
/// A imagem é reduzida para 1/4 em cada dimensão e desfocada com sigma `blur / 4`
/// (proporcional à redução), o que dá o mesmo resultado visual depois de ampliada:
/// - o desfoque esconde a ampliação que o `ContentFit::Cover` faz ao desenhar;
/// - o cálculo fica cerca de 16 vezes mais barato (16 vezes menos pixels);
/// - o envio à GPU também (uma textura 16 vezes menor).
///
/// Devolve largura, altura e os bytes RGBA do resultado. Se `rgba` não tiver o tamanho
/// de `width`x`height`, devolve a entrada sem mudanças.
pub fn blurred(width: u32, height: u32, rgba: Vec<u8>, blur: f32) -> (u32, u32, Vec<u8>) {
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return (width, height, rgba);
    }
    let Some(img) = RgbaImage::from_raw(width, height, rgba) else {
        return (width, height, Vec::new());
    };
    let (w, h) = ((width / SCALE).max(1), (height / SCALE).max(1));
    let small = imageops::resize(&img, w, h, FilterType::Triangle);
    drop(img);
    let sigma = blur / SCALE as f32;
    let out = if sigma > 0.0 { imageops::fast_blur(&small, sigma) } else { small };
    (w, h, out.into_raw())
}

/// [`blurred`] com o tempo gasto registrado em `RIME_LOCK_DEBUG`.
pub fn blurred_timed(width: u32, height: u32, rgba: Vec<u8>, blur: f32) -> (u32, u32, Vec<u8>) {
    let start = Instant::now();
    let out = blurred(width, height, rgba, blur);
    debug!("desfoque do fundo: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    out
}

/// Decodifica `path` e o desfoca numa thread, sem atrasar a abertura do bloqueio (a
/// imagem original pode ser grande, ex.: 5120x2880). Em caso de erro, avisa na saída de
/// erro e devolve `None` (fica só a cor).
pub async fn load_blurred(path: PathBuf, blur: f32) -> Option<Handle> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let result = image::ImageReader::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|r| r.with_guessed_format().map_err(|e| e.to_string()))
            .and_then(|r| r.decode().map_err(|e| e.to_string()))
            .map(|img| {
                let rgba = img.into_rgba8();
                let (w, h) = rgba.dimensions();
                let (w, h, rgba) = blurred_timed(w, h, rgba.into_raw(), blur);
                Handle::from_rgba(w, h, rgba)
            });
        let handle = match result {
            Ok(handle) => Some(handle),
            Err(e) => {
                // Sem eprintln!: ele entra em pânico se a saída de erro fechou (--daemonize).
                let _ = writeln!(std::io::stderr(), "rime-lock: {}: {e}; usando só a cor", path.display());
                None
            }
        };
        let _ = tx.send(handle);
    });
    rx.await.unwrap_or(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduces_dimensions() {
        let (w, h, rgba) = blurred(3440, 1440, vec![0; 3440 * 1440 * 4], 20.0);
        assert_eq!((w, h), (860, 360));
        assert_eq!(rgba.len(), 860 * 360 * 4);
        // Mínimo de 1 pixel.
        let (w, h, rgba) = blurred(2, 3, vec![0; 2 * 3 * 4], 8.0);
        assert_eq!((w, h), (1, 1));
        assert_eq!(rgba.len(), 4);
    }

    #[test]
    fn invalid_buffer_is_returned_unchanged() {
        let (w, h, rgba) = blurred(10, 10, vec![1; 7], 20.0);
        assert_eq!((w, h, rgba), (10, 10, vec![1; 7]));
    }

    #[test]
    fn spreads_brightness_to_neighbours() {
        // Ponto branco 8x8 (2x2 depois da redução) no centro de um fundo preto 160x160.
        let size = 160u32;
        let mut img = RgbaImage::from_pixel(size, size, image::Rgba([0, 0, 0, 255]));
        for y in 76..84 {
            for x in 76..84 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let (w, h, rgba) = blurred(size, size, img.into_raw(), 24.0);
        let out = RgbaImage::from_raw(w, h, rgba).unwrap();
        let center = out.get_pixel(w / 2, h / 2)[0];
        let neighbour = out.get_pixel(w / 2 + 4, h / 2)[0];
        let far = out.get_pixel(0, 0)[0];
        assert!(center < 255, "o centro deveria perder brilho: {center}");
        assert!(neighbour > 0, "o vizinho deveria ganhar brilho: {neighbour}");
        assert!(center > neighbour, "{center} <= {neighbour}");
        assert_eq!(far, 0);
    }

    /// Mede o desfoque com a cópia real do rime-bg:
    /// `cargo test --release -p rime-lock -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_with_rime_bg_cache() {
        let Some(path) = rime_core::wallpaper::read_current().into_iter().map(|(_, p)| p).next() else {
            println!("sem imagem do rime-bg");
            return;
        };
        let Some((w, h, rgba)) = rime_core::wallpaper::read_lock_cache(&path) else {
            println!("sem cópia válida para {}", path.display());
            return;
        };
        for blur in [20.0, 60.0] {
            let start = Instant::now();
            let (bw, bh, _) = blurred(w, h, rgba.clone(), blur);
            println!("blurred({w}x{h} -> {bw}x{bh}, {blur}): {:?}", start.elapsed());
        }
    }
}
