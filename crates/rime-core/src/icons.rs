//! Busca simplificada de ícones no padrão freedesktop (tema do usuário, herança, hicolor, pixmaps).
//! Usada pelo rime-launcher e pelo rime-notify.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum Icon {
    Svg(PathBuf),
    Raster(PathBuf),
}

pub struct IconFinder {
    base_dirs: Vec<PathBuf>,
    themes: Vec<String>,
}

const SIZES: &[&str] = &[
    "scalable", "48x48", "64x64", "96x96", "128x128", "256x256", "32x32", "512x512", "24x24",
];

impl Default for IconFinder {
    fn default() -> Self {
        Self::new()
    }
}

impl IconFinder {
    pub fn new() -> Self {
        let mut base_dirs = Vec::new();
        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            base_dirs.push(home.join(".icons"));
            let data_home = env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share"));
            base_dirs.push(data_home.join("icons"));
        }
        let data_dirs = env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        for d in data_dirs.split(':').filter(|d| !d.is_empty()) {
            base_dirs.push(PathBuf::from(d).join("icons"));
        }

        let mut finder = Self { base_dirs, themes: Vec::new() };
        let mut themes = Vec::new();
        if let Some(t) = user_icon_theme() {
            finder.push_with_parents(&t, &mut themes, 0);
        }
        for fallback in ["Adwaita", "hicolor"] {
            if !themes.iter().any(|t| t == fallback) {
                themes.push(fallback.to_string());
            }
        }
        finder.themes = themes;
        finder
    }

    fn push_with_parents(&self, theme: &str, out: &mut Vec<String>, depth: usize) {
        if depth > 5 || out.iter().any(|t| t == theme) {
            return;
        }
        out.push(theme.to_string());
        for base in &self.base_dirs {
            let index = base.join(theme).join("index.theme");
            if let Ok(content) = fs::read_to_string(index) {
                if let Some(line) = content.lines().find(|l| l.starts_with("Inherits=")) {
                    for parent in line["Inherits=".len()..].split(',') {
                        let parent = parent.trim();
                        if !parent.is_empty() {
                            self.push_with_parents(parent, out, depth + 1);
                        }
                    }
                }
                break;
            }
        }
    }

    /// Procura um ícone de aplicativo (categorias `apps` e `applications`).
    pub fn find(&self, name: &str) -> Option<Icon> {
        self.search(name, &["apps", "applications"], false)
    }

    /// Como [`IconFinder::find`], mas nas categorias pedidas (ex.: `actions`, `status`). Também
    /// procura nas pastas `symbolic/CATEGORIA`, usadas pelos ícones monocromáticos (Adwaita).
    pub fn find_in(&self, name: &str, categories: &[&str]) -> Option<Icon> {
        self.search(name, categories, true)
    }

    fn search(&self, name: &str, categories: &[&str], symbolic: bool) -> Option<Icon> {
        let path = Path::new(name);
        if path.is_absolute() {
            return path.is_file().then(|| classify(path.to_path_buf()));
        }
        for theme in &self.themes {
            for base in &self.base_dirs {
                let theme_dir = base.join(theme);
                if !theme_dir.is_dir() {
                    continue;
                }
                for size in SIZES {
                    for category in categories {
                        // Layout comum (tamanho/categoria) e o invertido usado por alguns temas.
                        for dir in [theme_dir.join(size).join(category), theme_dir.join(category).join(size)] {
                            for ext in ["svg", "png"] {
                                let candidate = dir.join(format!("{name}.{ext}"));
                                if candidate.is_file() {
                                    return Some(classify(candidate));
                                }
                            }
                        }
                    }
                }
                if symbolic {
                    for category in categories {
                        for ext in ["svg", "png"] {
                            let candidate = theme_dir.join("symbolic").join(category).join(format!("{name}.{ext}"));
                            if candidate.is_file() {
                                return Some(classify(candidate));
                            }
                        }
                    }
                }
            }
        }
        for ext in ["svg", "png", "xpm"] {
            let candidate = PathBuf::from(format!("/usr/share/pixmaps/{name}.{ext}"));
            if candidate.is_file() && ext != "xpm" {
                return Some(classify(candidate));
            }
        }
        None
    }
}

fn classify(path: PathBuf) -> Icon {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        Icon::Svg(path)
    } else {
        Icon::Raster(path)
    }
}

/// Tema de ícones do GTK (settings.ini), que costuma refletir o tema do sistema.
fn user_icon_theme() -> Option<String> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    for file in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        if let Ok(content) = fs::read_to_string(config.join(file)) {
            for line in content.lines() {
                if let Some((k, v)) = line.split_once('=')
                    && k.trim() == "gtk-icon-theme-name" {
                        let v = v.trim().trim_matches('"');
                        if !v.is_empty() {
                            return Some(v.to_string());
                        }
                    }
            }
        }
    }
    None
}
