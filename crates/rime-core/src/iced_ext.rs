//! Conversões para o iced, usadas pelos programas com interface gráfica.

use iced::font::{Family, Weight};
use iced::Font;

/// Peso numérico (100–900) para o tipo do iced.
pub fn weight(w: u16) -> Weight {
    match w {
        0..=149 => Weight::Thin,
        150..=249 => Weight::ExtraLight,
        250..=349 => Weight::Light,
        350..=449 => Weight::Normal,
        450..=549 => Weight::Medium,
        550..=649 => Weight::Semibold,
        650..=749 => Weight::Bold,
        750..=849 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

/// Fonte base a partir do nome da família (vazio ou `None` = padrão do sistema).
/// O iced exige um nome `'static`; a configuração vive o processo inteiro.
pub fn font(family: Option<&str>) -> Font {
    match family.map(str::trim).filter(|f| !f.is_empty()) {
        Some(name) => Font { family: Family::Name(Box::leak(name.to_string().into_boxed_str())), ..Font::DEFAULT },
        None => Font::DEFAULT,
    }
}
