//! Estado do Caps Lock.
//!
//! O iced não informa o Caps Lock nos modificadores. Duas fontes, então:
//! - o LED do teclado (`/sys/class/leds/*::capslock`), que o compositor acende e apaga;
//!   dá o estado já ao abrir a tela;
//! - a forma das letras digitadas: maiúscula sem Shift (ou minúscula com Shift) quer
//!   dizer Caps Lock ativado. Vale mesmo sem LED (ex.: teclado de notebook sem luz).

use std::fs;
use std::path::Path;

/// Lê os LEDs de Caps Lock; `None` se não houver nenhum.
pub fn led_state() -> Option<bool> {
    led_state_in(Path::new("/sys/class/leds"))
}

fn led_state_in(dir: &Path) -> Option<bool> {
    let mut found = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        if !entry.file_name().to_string_lossy().ends_with("::capslock") {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path().join("brightness")) else { continue };
        let on = text.trim().parse::<u32>().is_ok_and(|b| b > 0);
        found = Some(found.unwrap_or(false) || on);
    }
    found
}

/// Deduz o Caps Lock de um texto digitado; `None` se não der para saber (não é uma
/// letra com maiúscula e minúscula).
pub fn infer(text: &str, shift: bool) -> Option<bool> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() || !c.is_alphabetic() || c.to_uppercase().eq(c.to_lowercase()) {
        return None;
    }
    Some(c.is_uppercase() != shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inference() {
        assert_eq!(infer("a", false), Some(false));
        assert_eq!(infer("A", false), Some(true));
        assert_eq!(infer("A", true), Some(false));
        assert_eq!(infer("a", true), Some(true));
        assert_eq!(infer("Ç", false), Some(true));
        assert_eq!(infer("1", false), None);
        assert_eq!(infer("!", true), None);
        assert_eq!(infer("ab", false), None);
    }

    #[test]
    fn leds() {
        let dir = std::env::temp_dir().join(format!("rime-lock-leds-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("input3::capslock")).unwrap();
        fs::create_dir_all(dir.join("input3::numlock")).unwrap();
        fs::write(dir.join("input3::capslock/brightness"), "0\n").unwrap();
        fs::write(dir.join("input3::numlock/brightness"), "1\n").unwrap();
        assert_eq!(led_state_in(&dir), Some(false));
        fs::create_dir_all(dir.join("input9::capslock")).unwrap();
        fs::write(dir.join("input9::capslock/brightness"), "1\n").unwrap();
        assert_eq!(led_state_in(&dir), Some(true));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(led_state_in(&dir), None);
    }
}
