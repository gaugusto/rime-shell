//! Caminhos XDG usados pelo rime-shell.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn xdg_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
}

/// `$XDG_CONFIG_HOME` ou `~/.config`.
pub fn config_home() -> Option<PathBuf> {
    xdg_dir("XDG_CONFIG_HOME", ".config")
}

/// `$XDG_STATE_HOME` ou `~/.local/state`.
pub fn state_home() -> Option<PathBuf> {
    xdg_dir("XDG_STATE_HOME", ".local/state")
}

/// `~/.config/<program>/`.
pub fn config_dir(program: &str) -> Option<PathBuf> {
    config_home().map(|c| c.join(program))
}

/// `~/.config/<program>/<program>.conf`.
pub fn program_conf(program: &str) -> Option<PathBuf> {
    config_dir(program).map(|d| d.join(format!("{program}.conf")))
}

/// `~/.config/rime-shell/colors.conf`.
pub fn colors_conf() -> Option<PathBuf> {
    config_dir(crate::SHELL_NAME).map(|d| d.join("colors.conf"))
}

/// `~/.config/rime-shell/themes/`: um arquivo `NOME.conf` por tema.
pub fn themes_dir() -> Option<PathBuf> {
    config_dir(crate::SHELL_NAME).map(|d| d.join("themes"))
}

/// `~/.local/state/rime-shell/theme`: uma linha com o nome do tema selecionado.
pub fn theme_state() -> Option<PathBuf> {
    state_dir(crate::SHELL_NAME).map(|d| d.join("theme"))
}

/// `~/.config/rime-shell/profiles/`: um arquivo `NOME.conf` por perfil de aparência.
pub fn profiles_dir() -> Option<PathBuf> {
    config_dir(crate::SHELL_NAME).map(|d| d.join("profiles"))
}

/// `~/.local/state/rime-shell/profile`: uma linha com o nome do perfil selecionado.
pub fn profile_state() -> Option<PathBuf> {
    state_dir(crate::SHELL_NAME).map(|d| d.join("profile"))
}

/// `~/.local/state/<program>/`.
pub fn state_dir(program: &str) -> Option<PathBuf> {
    state_home().map(|s| s.join(program))
}

/// Cria `path` com `content` se ainda não existir. Erros são ignorados: o programa
/// continua com os valores padrão embutidos.
pub fn write_default(path: &Path, content: &str) {
    if path.exists() {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, content);
}

/// Caminho de um `.conf` com `~/` no começo expandido para `$HOME` (sem `~/`, devolve o próprio
/// caminho).
pub fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => env::var_os("HOME").map(|h| PathBuf::from(h).join(rest)).unwrap_or_else(|| p.into()),
        None => p.into(),
    }
}
