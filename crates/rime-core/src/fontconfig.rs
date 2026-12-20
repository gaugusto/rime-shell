//! Consulta mínima ao fontconfig (libfontconfig, ligada diretamente).
//!
//! Com `font = ""` nos `.conf`, a fonte deve ser a que o sistema usa para "sans-serif".
//! O `Font::DEFAULT` do iced não serve: o cosmic-text fixa a família genérica
//! SansSerif como "Open Sans" e, quando ela não está instalada, cai numa lista própria
//! de substitutas (Noto Sans…), sem consultar o fontconfig. Por isso perguntamos ao
//! fontconfig qual família ele escolhe (o mesmo que `fc-match sans-serif`) e passamos o
//! nome ao iced.

use std::ffi::{CStr, c_char, c_int, c_uchar};
use std::ptr;
use std::sync::OnceLock;

type FcBool = c_int;
type FcChar8 = c_uchar;

const FC_MATCH_PATTERN: c_int = 0;
const FC_RESULT_MATCH: c_int = 0;

#[repr(C)]
struct FcConfig {
    _private: [u8; 0],
}

#[repr(C)]
struct FcPattern {
    _private: [u8; 0],
}

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcInitLoadConfigAndFonts() -> *mut FcConfig;
    fn FcConfigDestroy(config: *mut FcConfig);
    fn FcNameParse(name: *const FcChar8) -> *mut FcPattern;
    fn FcConfigSubstitute(config: *mut FcConfig, p: *mut FcPattern, kind: c_int) -> FcBool;
    fn FcDefaultSubstitute(pattern: *mut FcPattern);
    fn FcFontMatch(config: *mut FcConfig, p: *mut FcPattern, result: *mut c_int) -> *mut FcPattern;
    fn FcPatternGetString(p: *const FcPattern, object: *const c_char, n: c_int, s: *mut *mut FcChar8) -> c_int;
    fn FcPatternDestroy(p: *mut FcPattern);
}

/// Família que o fontconfig escolhe para "sans-serif" (ex.: "DejaVu Sans").
///
/// A consulta é feita uma vez por processo; o nome fica vazado em memória porque o iced
/// exige `&'static str`. `None` se o fontconfig falhar ou não devolver família.
pub fn default_sans_family() -> Option<&'static str> {
    static FAMILY: OnceLock<Option<&'static str>> = OnceLock::new();
    *FAMILY.get_or_init(|| query("sans-serif").map(|name| &*Box::leak(name.into_boxed_str())))
}

/// Família escolhida pelo fontconfig para o padrão `name`.
fn query(name: &str) -> Option<String> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: cada ponteiro devolvido pelo fontconfig é conferido antes do uso e liberado
    // uma única vez; a string da família pertence a `matched` e é copiada antes de
    // `FcPatternDestroy(matched)`.
    unsafe {
        let config = FcInitLoadConfigAndFonts();
        if config.is_null() {
            return None;
        }
        let mut family = None;
        let pattern = FcNameParse(name.as_ptr().cast());
        if !pattern.is_null() {
            if FcConfigSubstitute(config, pattern, FC_MATCH_PATTERN) != 0 {
                FcDefaultSubstitute(pattern);
                let mut result = 0;
                let matched = FcFontMatch(config, pattern, &mut result);
                if !matched.is_null() {
                    let mut value: *mut FcChar8 = ptr::null_mut();
                    if FcPatternGetString(matched, c"family".as_ptr(), 0, &mut value) == FC_RESULT_MATCH
                        && !value.is_null()
                    {
                        let s = CStr::from_ptr(value.cast()).to_string_lossy().trim().to_string();
                        if !s.is_empty() {
                            family = Some(s);
                        }
                    }
                    FcPatternDestroy(matched);
                }
            }
            FcPatternDestroy(pattern);
        }
        FcConfigDestroy(config);
        family
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn sans_igual_ao_fc_match() {
        let family = default_sans_family();
        let Ok(out) = Command::new("fc-match").args(["-f", "%{family[0]}", "sans-serif"]).output() else {
            return; // sem fc-match: basta não entrar em pânico
        };
        let expected = String::from_utf8_lossy(&out.stdout).trim().to_string();
        assert!(out.status.success() && !expected.is_empty());
        assert_eq!(family, Some(expected.as_str()));
        // A segunda chamada usa o valor guardado.
        assert_eq!(default_sans_family().map(str::as_ptr), family.map(str::as_ptr));
    }

    /// Mede a primeira consulta: `cargo test --release -p rime-core --features iced
    /// tempo_da_consulta -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn tempo_da_consulta() {
        let start = std::time::Instant::now();
        let family = query("sans-serif");
        eprintln!("fontconfig: {family:?} em {:?}", start.elapsed());
    }
}
