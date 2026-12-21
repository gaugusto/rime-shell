//! Temas de cores do rime-shell.
//!
//! Um tema é um arquivo `~/.config/rime-shell/themes/NOME.conf` com a seção `[colors]`
//! (os mesmos nomes de cor de `colors.conf`). O tema selecionado fica em
//! `~/.local/state/rime-shell/theme`, uma linha com o nome sem extensão.
//!
//! Os temas embutidos (`catppuccin-mocha`, `dracula`, `gruvbox-dark`, `nord` e `tokyonight-storm`) são gravados em
//! `themes/` na primeira execução, quando faltam; arquivos existentes não são alterados.
//! A montagem da paleta (padrão → tema → `colors.conf`) está em [`crate::colors`].
//!
//! Para trocar o tema, use [`set_theme`]. Os programas que ficam de pé recarregam as cores
//! sozinhos quando o estado ou a pasta mudam (feature `watch`, veja [`crate::watch`]).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::paths;

/// Tema usado quando não há seleção (ou quando o selecionado não existe).
pub const DEFAULT_THEME: &str = "tokyonight-storm";

/// Temas embutidos: (nome, texto do `.conf`).
pub const BUILTIN_THEMES: &[(&str, &str)] = &[
    ("catppuccin-mocha", include_str!("../../../config/themes/catppuccin-mocha.conf")),
    ("dracula", include_str!("../../../config/themes/dracula.conf")),
    ("gruvbox-dark", include_str!("../../../config/themes/gruvbox-dark.conf")),
    ("nord", include_str!("../../../config/themes/nord.conf")),
    ("tokyonight-storm", include_str!("../../../config/themes/tokyonight-storm.conf")),
];

/// Texto de um tema embutido, se existir.
pub fn builtin(name: &str) -> Option<&'static str> {
    BUILTIN_THEMES.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
}

/// Nome de tema válido: minúsculas, dígitos, `-` e `_`; começa com letra ou dígito.
/// Isso impede caminhos como `../algo` e nomes com espaço ou maiúsculas.
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    first_ok
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Nomes dos temas disponíveis, ordenados: união dos embutidos e dos `NOME.conf` de `themes/`.
pub fn list_themes() -> Vec<String> {
    list_in(paths::themes_dir().as_deref())
}

/// Nome do tema selecionado (sem verificar se existe). Sem seleção, vale [`DEFAULT_THEME`].
pub fn current_theme() -> String {
    read_selected(paths::theme_state().as_deref()).unwrap_or_else(|| DEFAULT_THEME.to_string())
}

/// Seleciona o tema `name` (sem `.conf`). Erro se o nome for inválido ou o tema não existir.
/// A gravação é atômica (arquivo temporário + rename) e cria a pasta de estado se faltar.
pub fn set_theme(name: &str) -> Result<(), String> {
    set_in(paths::themes_dir().as_deref(), paths::theme_state().as_deref(), name)
}

/// Troca para o tema seguinte ao atual, na ordem de [`list_themes`], voltando ao primeiro depois
/// do último. Se o atual não estiver na lista, vai para o primeiro. Devolve o nome escolhido.
pub fn next_theme() -> Result<String, String> {
    next_in(paths::themes_dir().as_deref(), paths::theme_state().as_deref())
}

pub(crate) fn list_in(themes: Option<&Path>) -> Vec<String> {
    let mut names: BTreeSet<String> = BUILTIN_THEMES.iter().map(|(n, _)| n.to_string()).collect();
    if let Some(dir) = themes {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let is_conf = path.extension().is_some_and(|e| e == "conf") && path.is_file();
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()).filter(|s| is_conf && is_valid_name(s)) {
                names.insert(stem.to_string());
            }
        }
    }
    names.into_iter().collect()
}

/// Lê o nome selecionado: primeira linha não vazia do arquivo de estado.
pub(crate) fn read_selected(state: Option<&Path>) -> Option<String> {
    let text = fs::read_to_string(state?).ok()?;
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

pub(crate) fn set_in(themes: Option<&Path>, state: Option<&Path>, name: &str) -> Result<(), String> {
    let name = name.trim();
    if !is_valid_name(name) {
        return Err(format!("nome de tema inválido: {name} (use letras minúsculas, dígitos, - e _)"));
    }
    if !list_in(themes).iter().any(|n| n == name) {
        return Err(format!("tema inexistente: {name}"));
    }
    let state = state.ok_or("não foi possível achar a pasta de estado (HOME não definido)")?;
    if let Some(dir) = state.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = state.with_extension("tmp");
    fs::write(&tmp, format!("{name}\n")).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, state).map_err(|e| format!("{}: {e}", state.display()))
}

pub(crate) fn next_in(themes: Option<&Path>, state: Option<&Path>) -> Result<String, String> {
    let names = list_in(themes);
    let current = read_selected(state).unwrap_or_else(|| DEFAULT_THEME.to_string());
    let next = match names.iter().position(|n| *n == current) {
        Some(i) => names[(i + 1) % names.len()].clone(),
        None => names.first().cloned().ok_or("nenhum tema disponível")?,
    };
    set_in(themes, state, &next)?;
    Ok(next)
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Diretório temporário exclusivo do teste (não usa XDG_* nem o HOME real).
    pub fn tmpdir(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rime-core-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::tmpdir;
    use super::*;

    #[test]
    fn names() {
        assert!(is_valid_name("catppuccin-mocha"));
        assert!(is_valid_name("tema_2"));
        assert!(!is_valid_name(""));
        assert!(!is_valid_name("../x"));
        assert!(!is_valid_name("Com Espaço"));
        assert!(!is_valid_name("-inicio"));
        assert!(!is_valid_name("nome.conf"));
    }

    #[test]
    fn list_is_sorted_union() {
        let dir = tmpdir("list");
        fs::write(dir.join("aaa.conf"), "").unwrap();
        fs::write(dir.join("catppuccin-mocha.conf"), "").unwrap(); // repetido: não duplica
        fs::write(dir.join("Ruim.conf"), "").unwrap(); // nome inválido: ignorado
        fs::write(dir.join("solto.txt"), "").unwrap(); // extensão errada: ignorado
        let names = list_in(Some(&dir));
        assert_eq!(names, vec!["aaa", "catppuccin-mocha", "dracula", "gruvbox-dark", "nord", "tokyonight-storm"]);
        assert_eq!(list_in(None), vec!["catppuccin-mocha", "dracula", "gruvbox-dark", "nord", "tokyonight-storm"]);
    }

    #[test]
    fn set_and_read_back() {
        let dir = tmpdir("set");
        let state = dir.join("estado").join("theme");
        assert_eq!(read_selected(Some(&state)), None);
        set_in(Some(&dir), Some(&state), " catppuccin-mocha ").unwrap();
        assert_eq!(read_selected(Some(&state)).as_deref(), Some("catppuccin-mocha"));
        assert_eq!(fs::read_to_string(&state).unwrap(), "catppuccin-mocha\n");
        assert!(!state.with_extension("tmp").exists(), "o temporário some após o rename");
    }

    #[test]
    fn set_rejects_unknown_and_invalid() {
        let dir = tmpdir("reject");
        let state = dir.join("theme");
        assert!(set_in(Some(&dir), Some(&state), "nao-existe").unwrap_err().contains("inexistente"));
        assert!(set_in(Some(&dir), Some(&state), "../x").unwrap_err().contains("inválido"));
        assert!(!state.exists(), "nada é gravado quando a troca é recusada");
    }

    #[test]
    fn next_advances_in_order() {
        let dir = tmpdir("next");
        let state = dir.join("theme");
        // Sem seleção, o atual é o padrão (tokyonight-storm, último da lista): volta ao primeiro.
        assert_eq!(next_in(Some(&dir), Some(&state)).unwrap(), "catppuccin-mocha");
        assert_eq!(next_in(Some(&dir), Some(&state)).unwrap(), "dracula");
        assert_eq!(read_selected(Some(&state)).as_deref(), Some("dracula"));
    }

    #[test]
    fn next_wraps_from_last_to_first() {
        let dir = tmpdir("next-wrap");
        let state = dir.join("theme");
        set_in(Some(&dir), Some(&state), "tokyonight-storm").unwrap();
        assert_eq!(next_in(Some(&dir), Some(&state)).unwrap(), "catppuccin-mocha");
    }

    #[test]
    fn next_from_unknown_goes_to_first() {
        let dir = tmpdir("next-unknown");
        let state = dir.join("theme");
        fs::write(&state, "tema-sumido\n").unwrap();
        assert_eq!(next_in(Some(&dir), Some(&state)).unwrap(), "catppuccin-mocha");
    }

    #[test]
    fn read_ignores_blank_lines_and_spaces() {
        let dir = tmpdir("read");
        let state = dir.join("theme");
        fs::write(&state, "\n  tokyonight-storm  \nlixo\n").unwrap();
        assert_eq!(read_selected(Some(&state)).as_deref(), Some("tokyonight-storm"));
    }
}
