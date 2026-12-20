//! Estado do "não perturbe", guardado em `~/.local/state/rime-notify/dnd` para
//! continuar valendo depois de reiniciar o rime-notify (ou a sessão).

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    rime_core::paths::state_dir(crate::PROGRAM).map(|d| d.join("dnd"))
}

pub fn load() -> bool {
    path().and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|s| s.trim() == "1")
}

pub fn save(on: bool) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, if on { "1\n" } else { "0\n" }) {
        eprintln!("{}: não foi possível guardar o não perturbe em {}: {e}", crate::PROGRAM, path.display());
    }
}
