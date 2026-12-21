//! Ícones do OSD: alto-falante do volume (os mesmos da barra) e sol do brilho.
//! Desenhados em preto; a cor vem do estilo do `svg` (como na barra).

use iced::widget::svg;

use crate::volume::Icon;

/// Alto-falante com as ondas conforme o nível (uma, duas ou três).
const LOW: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M15 9.2a4 4 0 0 1 0 5.6" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const MEDIUM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M15 9.2a4 4 0 0 1 0 5.6M17.8 6.8a7.5 7.5 0 0 1 0 10.4" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const HIGH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M15 9.2a4 4 0 0 1 0 5.6M17.8 6.8a7.5 7.5 0 0 1 0 10.4M20.5 4.5a11 11 0 0 1 0 15" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
/// Alto-falante riscado (mudo ou volume 0): o traço tem um vão em volta.
const MUTED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="m"><rect width="24" height="24" fill="white"/><path d="M3 3L21 21" stroke="black" stroke-width="4.5"/></mask></defs><path mask="url(#m)" d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M3.5 3.5L20.5 20.5" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
/// Sol: disco no centro e oito raios (brilho).
const SUN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="4.5"/><path d="M12 2.5v2.6M12 18.9v2.6M2.5 12h2.6M18.9 12h2.6M5.3 5.3l1.8 1.8M16.9 16.9l1.8 1.8M5.3 18.7l1.8-1.8M16.9 7.1l1.8-1.8" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;

/// Handles dos ícones, criados uma vez.
pub struct Icons {
    muted: svg::Handle,
    low: svg::Handle,
    medium: svg::Handle,
    high: svg::Handle,
    sun: svg::Handle,
}

impl Icons {
    pub fn new() -> Self {
        Self {
            muted: svg::Handle::from_memory(MUTED),
            low: svg::Handle::from_memory(LOW),
            medium: svg::Handle::from_memory(MEDIUM),
            high: svg::Handle::from_memory(HIGH),
            sun: svg::Handle::from_memory(SUN),
        }
    }

    pub fn volume(&self, icon: Icon) -> &svg::Handle {
        match icon {
            Icon::Muted => &self.muted,
            Icon::Low => &self.low,
            Icon::Medium => &self.medium,
            Icon::High => &self.high,
        }
    }

    pub fn sun(&self) -> &svg::Handle {
        &self.sun
    }
}
