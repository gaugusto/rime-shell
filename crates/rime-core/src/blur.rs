//! Fundo desfocado (feature `blur`): usado pelo rime-lock e pelo rime-power.
//!
//! [`decode_rgba`] lê uma imagem do disco, [`blurred`] a reduz e desfoca, e [`load_blurred`]
//! faz as duas coisas numa thread, sem atrasar a interface. A cópia já decodida que o rime-bg
//! grava (`wallpaper::read_lock_cache`) dispensa a decodificação: basta [`blurred`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_channel::oneshot;
use image::RgbaImage;
use image::imageops::{self, FilterType};

/// Fator de redução antes do desfoque, em cada dimensão.
const SCALE: u32 = 4;

/// Imagem RGBA: largura, altura e bytes (`width * height * 4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Desfoca a imagem RGBA `width`x`height` com raio `blur`, em pixels da tela.
///
/// A imagem é reduzida para 1/4 em cada dimensão e desfocada com sigma `blur / 4`
/// (proporcional à redução), o que dá o mesmo resultado visual depois de ampliada:
/// - o desfoque esconde a ampliação que o `ContentFit::Cover` faz ao desenhar;
/// - o cálculo fica cerca de 16 vezes mais barato (16 vezes menos pixels);
/// - o envio à GPU também (uma textura 16 vezes menor).
///
/// Se `rgba` não tiver o tamanho de `width`x`height`, devolve a entrada sem mudanças.
pub fn blurred(width: u32, height: u32, rgba: Vec<u8>, blur: f32) -> Rgba {
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Rgba { width, height, pixels: rgba };
    }
    let Some(img) = RgbaImage::from_raw(width, height, rgba) else {
        return Rgba { width, height, pixels: Vec::new() };
    };
    let (w, h) = ((width / SCALE).max(1), (height / SCALE).max(1));
    let small = imageops::resize(&img, w, h, FilterType::Triangle);
    drop(img);
    let sigma = blur / SCALE as f32;
    let out = if sigma > 0.0 { imageops::fast_blur(&small, sigma) } else { small };
    Rgba { width: w, height: h, pixels: out.into_raw() }
}

/// Decodifica o arquivo `path` (qualquer formato que a crate `image` reconheça) em RGBA.
/// Erro: uma mensagem curta, para quem chama mostrar.
pub fn decode_rgba(path: &Path) -> Result<Rgba, String> {
    let img = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(Rgba { width, height, pixels: rgba.into_raw() })
}

/// Decodifica `path` e o desfoca numa thread; a interface espera o resultado sem travar.
/// Devolve também o tempo gasto só no desfoque (para medição). Erros de decodificação
/// voltam como `Err`; se a thread falhar, o erro é "a thread terminou sem resultado".
pub async fn load_blurred(path: PathBuf, blur: f32) -> Result<(Rgba, Duration), String> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let result = decode_rgba(&path).map(|img| {
            let start = Instant::now();
            let out = blurred(img.width, img.height, img.pixels, blur);
            (out, start.elapsed())
        });
        let _ = tx.send(result);
    });
    rx.await.unwrap_or_else(|_| Err("a thread de decodificação terminou sem resultado".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduces_dimensions() {
        let out = blurred(3440, 1440, vec![0; 3440 * 1440 * 4], 20.0);
        assert_eq!((out.width, out.height), (860, 360));
        assert_eq!(out.pixels.len(), 860 * 360 * 4);
        // Mínimo de 1 pixel.
        let out = blurred(2, 3, vec![0; 2 * 3 * 4], 8.0);
        assert_eq!((out.width, out.height), (1, 1));
        assert_eq!(out.pixels.len(), 4);
    }

    #[test]
    fn invalid_buffer_is_returned_unchanged() {
        let out = blurred(10, 10, vec![1; 7], 20.0);
        assert_eq!(out, Rgba { width: 10, height: 10, pixels: vec![1; 7] });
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
        let out = blurred(size, size, img.into_raw(), 24.0);
        let back = RgbaImage::from_raw(out.width, out.height, out.pixels).unwrap();
        let (w, h) = (out.width, out.height);
        let center = back.get_pixel(w / 2, h / 2)[0];
        let neighbour = back.get_pixel(w / 2 + 4, h / 2)[0];
        let far = back.get_pixel(0, 0)[0];
        assert!(center < 255, "o centro deveria perder brilho: {center}");
        assert!(neighbour > 0, "o vizinho deveria ganhar brilho: {neighbour}");
        assert!(center > neighbour, "{center} <= {neighbour}");
        assert_eq!(far, 0);
    }

    #[test]
    fn decode_missing_file_is_an_error() {
        assert!(decode_rgba(Path::new("/nao/existe/fundo.png")).is_err());
    }

    /// Mede o desfoque com a cópia real do rime-bg:
    /// `cargo test --release -p rime-core --features blur -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_with_rime_bg_cache() {
        let Some(path) = crate::wallpaper::read_current().into_iter().map(|(_, p)| p).next() else {
            println!("sem imagem do rime-bg");
            return;
        };
        let Some((w, h, rgba)) = crate::wallpaper::read_lock_cache(&path) else {
            println!("sem cópia válida para {}", path.display());
            return;
        };
        for blur in [20.0, 60.0] {
            let start = Instant::now();
            let out = blurred(w, h, rgba.clone(), blur);
            println!("blurred({w}x{h} -> {}x{}, {blur}): {:?}", out.width, out.height, start.elapsed());
        }
    }

    /// Mede decodificar e desfocar um arquivo: `RIME_BLUR_IMAGE=/caminho cargo test --release
    /// -p rime-core --features blur -- --ignored --nocapture measure_file`.
    #[test]
    #[ignore]
    fn measure_file() {
        let Some(path) = std::env::var_os("RIME_BLUR_IMAGE") else {
            println!("defina RIME_BLUR_IMAGE");
            return;
        };
        let path = PathBuf::from(path);
        let start = Instant::now();
        let img = decode_rgba(&path).expect("decodificar");
        let decode = start.elapsed();
        let (w, h) = (img.width, img.height);
        let start = Instant::now();
        let out = blurred(w, h, img.pixels, 20.0);
        println!("decodificar {w}x{h}: {decode:?}; desfocar ({} x {}): {:?}", out.width, out.height, start.elapsed());
    }
}
