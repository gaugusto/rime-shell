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
    /// A pasta configurada (relida por `refresh`); `None` sem imagem. Um arquivo único não
    /// tem lista para reler: se ele muda no lugar, o app decodifica de novo pelo caminho.
    folder: Option<PathBuf>,
    /// Ordem ao acaso (a primeira imagem de uma pasta que estava vazia também é sorteada).
    random: bool,
}

impl Source {
    pub fn new(look: &Look) -> Self {
        let folder = look.image.clone().filter(|p| p.is_dir());
        let files = match &look.image {
            Some(p) if p.is_dir() => list_images(p),
            Some(p) => vec![p.clone()],
            None => Vec::new(),
        };
        let random = look.order == Order::Random;
        let mut s = Self { files, index: 0, since: Instant::now(), rng: seed(), folder, random };
        if s.random && s.files.len() > 1 {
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

    /// Relê a pasta e mantém a imagem atual e o tempo do rodízio. Devolve se a imagem da
    /// tela tem de mudar. Regras:
    /// - a atual continua na lista: fica, mesmo com imagens novas antes ou depois dela;
    /// - a atual sumiu: passa para a que ocupava a posição seguinte na ordem antiga (ou a
    ///   primeira, se não houver mais nenhuma depois dela);
    /// - a pasta estava vazia e chegou uma imagem: mostra a primeira (ou uma ao acaso);
    /// - a pasta ficou vazia: o monitor volta à cor de fundo (`current` dá `None`).
    ///
    /// Um arquivo único não muda aqui (devolve `false`).
    pub fn refresh(&mut self) -> bool {
        let Some(folder) = self.folder.clone() else { return false };
        let fresh = list_images(&folder);
        if fresh == self.files {
            return false;
        }
        let old = std::mem::replace(&mut self.files, fresh);
        if self.files.is_empty() {
            self.index = 0;
            return true;
        }
        if old.is_empty() {
            self.index = if self.random && self.files.len() > 1 { self.random_index() } else { 0 };
            self.since = Instant::now();
            return true;
        }
        let current = old.get(self.index);
        if let Some(i) = current.and_then(|c| self.files.iter().position(|f| f == c)) {
            self.index = i;
            return false;
        }
        // A atual saiu da pasta: a próxima da ordem antiga que ainda existe (com volta).
        let next = old.iter().skip(self.index + 1).find(|f| self.files.contains(f));
        self.index = next.and_then(|f| self.files.iter().position(|x| x == f)).unwrap_or(0);
        true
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

    /// Pasta temporária exclusiva do teste, já criada e vazia.
    fn pasta(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rime-bg-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn nome(s: &Source) -> Option<String> {
        s.current().map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
    }

    fn criar(dir: &Path, arquivos: &[&str]) {
        for f in arquivos {
            std::fs::write(dir.join(f), b"").unwrap();
        }
    }

    #[test]
    fn refresh_keeps_current_and_adds_new_images() {
        let dir = pasta("refresh-novas");
        criar(&dir, &["b.png", "c.png", "d.png"]);
        let l = look(&dir, Order::Sequential, Duration::from_secs(60));
        let mut s = Source::new(&l);
        s.index = 1;
        assert_eq!(nome(&s).as_deref(), Some("c.png"));
        let since = s.since;

        // Imagens novas antes e depois da atual: a atual continua, sem pular.
        criar(&dir, &["a.png", "e.png"]);
        assert!(!s.refresh(), "imagens novas não trocam a imagem da tela");
        assert_eq!(nome(&s).as_deref(), Some("c.png"));
        assert_eq!(s.len(), 5);
        assert_eq!(s.since, since, "o tempo do rodízio não recomeça");
        // Sem mudança nenhuma, nada acontece.
        assert!(!s.refresh());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refresh_removed_current_goes_to_next_then_wraps() {
        let dir = pasta("refresh-removida");
        criar(&dir, &["a.png", "b.png", "c.png", "d.png"]);
        let l = look(&dir, Order::Sequential, Duration::from_secs(60));
        let mut s = Source::new(&l);
        s.index = 1;
        std::fs::remove_file(dir.join("b.png")).unwrap();
        assert!(s.refresh(), "a atual saiu: a tela muda");
        assert_eq!(nome(&s).as_deref(), Some("c.png"), "passa para a posição seguinte");

        // Atual é a última: a seguinte é a primeira (com volta).
        s.index = s.files.iter().position(|f| f.ends_with("d.png")).unwrap();
        std::fs::remove_file(dir.join("d.png")).unwrap();
        assert!(s.refresh());
        assert_eq!(nome(&s).as_deref(), Some("a.png"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refresh_empty_folder_goes_to_color_and_back() {
        let dir = pasta("refresh-vazia");
        criar(&dir, &["x.png"]);
        let l = look(&dir, Order::Sequential, Duration::from_secs(60));
        let mut s = Source::new(&l);
        assert_eq!(nome(&s).as_deref(), Some("x.png"));

        // Ficou vazia: sem imagem (o monitor mostra a cor).
        std::fs::remove_file(dir.join("x.png")).unwrap();
        assert!(s.refresh());
        assert!(s.current().is_none());
        assert_eq!(s.len(), 0);
        assert!(!s.refresh(), "continuar vazia não muda nada");

        // Chegou uma imagem: ela aparece.
        criar(&dir, &["y.png"]);
        assert!(s.refresh());
        assert_eq!(nome(&s).as_deref(), Some("y.png"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refresh_random_keeps_current() {
        let dir = pasta("refresh-ao-acaso");
        criar(&dir, &["a.png", "b.png", "c.png", "d.png"]);
        let l = look(&dir, Order::Random, Duration::from_secs(60));
        let mut s = Source::new(&l);
        let atual = nome(&s).unwrap();
        criar(&dir, &["0.png", "z.png"]);
        assert!(!s.refresh());
        assert_eq!(nome(&s).as_deref(), Some(atual.as_str()));

        // Atual removida: cai numa imagem que existe.
        std::fs::remove_file(dir.join(&atual)).unwrap();
        assert!(s.refresh());
        let nova = nome(&s).unwrap();
        assert_ne!(nova, atual);
        assert!(dir.join(&nova).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refresh_single_file_does_not_change_list() {
        let dir = pasta("refresh-arquivo");
        criar(&dir, &["unico.png"]);
        let arquivo = dir.join("unico.png");
        let l = look(&arquivo, Order::Sequential, Duration::from_secs(60));
        let mut s = Source::new(&l);
        criar(&dir, &["outro.png"]);
        // A troca de conteúdo de um arquivo único é tratada pelo app (pelo caminho).
        assert!(!s.refresh());
        assert_eq!(s.current(), Some(arquivo.as_path()));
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
