//! Imagem atual de um monitor: um arquivo, ou uma pasta percorrida em ordem ou ao acaso.
//! Aqui só se escolhe o arquivo; a decodificação fica com o app (numa thread).

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use crate::config::{Look, Order};

/// Extensões que o iced decodifica (crate `image` com os formatos padrão).
const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "tga", "qoi"];

pub struct Source {
    files: Vec<PathBuf>,
    index: usize,
    since: Instant,
    rng: u64,
}

impl Source {
    pub fn new(look: &Look) -> Self {
        let files = match &look.image {
            Some(p) if p.is_dir() => list_images(p),
            Some(p) => vec![p.clone()],
            None => Vec::new(),
        };
        let mut s = Self { files, index: 0, since: Instant::now(), rng: seed() };
        if look.order == Order::Random && s.files.len() > 1 {
            s.index = s.random_index();
        }
        s
    }

    /// Imagens encontradas (0 com pasta vazia ou sem imagem configurada).
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn current(&self) -> Option<&Path> {
        self.files.get(self.index).map(PathBuf::as_path)
    }

    /// Troca de imagem se o intervalo passou. Devolve se trocou.
    pub fn tick(&mut self, look: &Look) -> bool {
        if self.files.len() < 2 || look.interval.is_zero() || self.since.elapsed() < look.interval {
            return false;
        }
        self.index = match look.order {
            Order::Sequential => (self.index + 1) % self.files.len(),
            Order::Random => self.random_index(),
        };
        self.since = Instant::now();
        true
    }

    /// Índice ao acaso, diferente do atual (xorshift: não precisa de nada melhor aqui).
    fn random_index(&mut self) -> usize {
        let n = self.files.len();
        loop {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            let i = (self.rng % n as u64) as usize;
            if i != self.index || n == 1 {
                return i;
            }
        }
    }
}

fn seed() -> u64 {
    let t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    (t ^ (std::process::id() as u64).rotate_left(32)) | 1
}

/// Imagens da pasta (sem subpastas), em ordem alfabética.
pub fn list_images(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        })
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Mode;
    use std::time::Duration;

    fn look(image: &Path, order: Order, interval: Duration) -> Look {
        Look { image: Some(image.to_path_buf()), mode: Mode::Fill, color: iced::Color::BLACK, interval, order }
    }

    #[test]
    fn folder_rotation() {
        let dir = std::env::temp_dir().join(format!("rime-bg-teste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["b.PNG", "a.jpg", "c.webp", "nota.txt"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let names = |s: &Source| s.current().unwrap().file_name().unwrap().to_string_lossy().into_owned();

        let l = look(&dir, Order::Sequential, Duration::ZERO);
        let mut s = Source::new(&l);
        assert_eq!(s.len(), 3);
        assert_eq!(names(&s), "a.jpg");
        assert!(!s.tick(&l), "intervalo 0 não troca");

        let l = look(&dir, Order::Sequential, Duration::from_nanos(1));
        let mut s = Source::new(&l);
        std::thread::sleep(Duration::from_millis(2));
        assert!(s.tick(&l));
        assert_eq!(names(&s), "b.PNG");

        let l = look(&dir, Order::Random, Duration::from_nanos(1));
        let mut s = Source::new(&l);
        let before = names(&s);
        std::thread::sleep(Duration::from_millis(2));
        assert!(s.tick(&l));
        assert_ne!(names(&s), before, "ao acaso não repete a atual");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn no_image() {
        let l = Look { image: None, mode: Mode::Fill, color: iced::Color::BLACK, interval: Duration::ZERO, order: Order::Sequential };
        let s = Source::new(&l);
        assert_eq!(s.len(), 0);
        assert!(s.current().is_none());
    }
}
