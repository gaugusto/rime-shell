//! Contagem de uso dos aplicativos, para ordenar os mais usados primeiro.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

fn history_path() -> Option<PathBuf> {
    rime_core::paths::state_dir(crate::PROGRAM).map(|d| d.join("history"))
}

/// Histórico do rauncher, nome antigo deste launcher. É lido uma vez, se ainda não
/// existir histórico do rime-launcher, para a ordem dos apps não recomeçar do zero.
fn legacy_path() -> Option<PathBuf> {
    rime_core::paths::state_dir("rauncher").map(|d| d.join("history"))
}

/// Formato: uma linha por app, `contagem<TAB>id`.
pub fn load() -> HashMap<String, u32> {
    let content = history_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .or_else(|| legacy_path().and_then(|p| fs::read_to_string(p).ok()));
    let Some(content) = content else { return HashMap::new() };
    content
        .lines()
        .filter_map(|line| {
            let (count, id) = line.split_once('\t')?;
            Some((id.to_string(), count.parse().ok()?))
        })
        .collect()
}

pub fn record(id: &str) {
    let Some(path) = history_path() else { return };
    let mut map = load();
    *map.entry(id.to_string()).or_insert(0) += 1;

    let mut items: Vec<_> = map.into_iter().collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let content: String = items.iter().map(|(id, n)| format!("{n}\t{id}\n")).collect();

    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    // Escreve num arquivo temporário e renomeia, para não corromper o histórico.
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, content).is_ok() {
        let _ = fs::rename(tmp, path);
    }
}
