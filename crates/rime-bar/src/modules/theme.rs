//! Tema de cores: mostra um ícone de "trocar tema"; clique abre um menu com todos os temas.
//!
//! O módulo desenha só o botão. O menu em si (superfície própria, fora da barra, fechada por
//! clique fora ou Esc) é montado pelo `app.rs`, que sabe o monitor e a posição do módulo. A lista
//! é relida ao abrir, então temas novos aparecem sem reiniciar.

use iced::widget::{mouse_area, svg};
use iced::{mouse, Color, Element, Task};
use rime_core::reader::Reader;
use rime_core::{theme as themes, Palette};

use super::menu;
use super::{Common, Context};

/// Ícone de paleta de pintor (uma cor só: a cor vem da chave `foreground`).
const PALETTE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M12 2.5C6.8 2.5 2.5 6.6 2.5 11.7c0 3.1 2.2 5.3 5 5.3h1.6c.9 0 1.5.7 1.5 1.5 0 .4-.2.8-.4 1.1-.3.4-.4.8-.4 1.2 0 .9.7 1.7 1.7 1.7 5.3 0 9.5-4.3 9.5-9.6C21.5 6.4 17.2 2.5 12 2.5zM6 10a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM9 6.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM13.5 6.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM15 10.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z"/></svg>"#;

/// Chaves próprias do tema; as do painel (`menu-*`) estão em [`menu::KEYS`].
pub const KEYS: &[&str] = &[
    "icon-size",
    "show-icon",
    "icon-color",
    "menu-swatches",
    "menu-swatch-radius",
    "menu-swatch-size",
    "menu-swatch-spacing",
];

#[derive(Debug, Clone)]
pub enum Message {
    /// Clique no módulo: abre (ou fecha) o menu no monitor `output`. A barra trata isso.
    Open(String),
}

/// Cores da prévia de cada tema, na ordem de [`PREVIEW_KEYS`]: quadradinhos ao lado do nome.
pub const PREVIEW_KEYS: [&str; 6] = ["background", "accent", "accent-alt", "success", "warning", "error"];

/// Itens do menu: cada tema, com as cores da prévia se `swatches`. Lido ao abrir o menu.
pub fn items(swatches: bool) -> Vec<menu::Item> {
    themes::list_themes()
        .into_iter()
        .map(|name| {
            let swatches = if swatches { swatches_of(&name).to_vec() } else { Vec::new() };
            menu::Item { name, detail: None, swatches }
        })
        .collect()
}

/// Cores da prévia de `name`; cor que o tema não tem vira transparente.
fn swatches_of(name: &str) -> [Color; 6] {
    let palette = Palette::preview(name);
    PREVIEW_KEYS.map(|key| palette.as_ref().and_then(|p| p.get(key)).map(Into::into).unwrap_or(Color::TRANSPARENT))
}

pub struct Theme {
    pub common: Common,
    icon: svg::Handle,
    icon_size: f32,
    show_icon: bool,
    icon_color: Option<Color>,
    /// Tema selecionado (marcado com ✓ no menu).
    current: String,
    /// Menu aberto: a barra liga e desliga pelo `set_open` ao abrir e fechar o menu.
    open: bool,
    /// Prévias de cores no menu (`menu-swatches`).
    swatches: bool,
    pub menu: menu::Style,
}

impl Theme {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        let swatch_radius = r.length(section, "menu-swatch-radius", 2.0);
        let swatch_size = r.length_opt(section, "menu-swatch-size").map(|v| v.max(0.0));
        let swatch_spacing = r.length(section, "menu-swatch-spacing", 3.0);
        Self {
            icon: svg::Handle::from_memory(PALETTE),
            icon_size: r.length_opt(section, "icon-size").unwrap_or(common.font_size + 3.0).max(6.0),
            show_icon: r.boolean(section, "show-icon", true),
            icon_color: r.color_opt(section, "icon-color").map(Into::into),
            current: themes::current_theme(),
            open: false,
            swatches: r.boolean(section, "menu-swatches", true),
            menu: menu::Style::from_conf(r, section, &common).with_swatches(swatch_radius, swatch_size, swatch_spacing),
            common,
        }
    }

    /// Relê o tema selecionado (depois de uma troca ou recarga das cores).
    pub fn set_current(&mut self, name: String) {
        self.current = name;
    }

    /// Nome do tema selecionado (marcado no menu).
    pub fn current(&self) -> &str {
        &self.current
    }

    /// Itens do menu, conforme `menu-swatches`.
    pub fn items(&self) -> Vec<menu::Item> {
        items(self.swatches)
    }

    /// Liga ou desliga o menu aberto (a barra chama ao abrir e ao fechar o menu).
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    /// Selecionado enquanto o menu de temas está aberto.
    pub fn selected(&self) -> bool {
        self.open
    }

    /// Na recarga das cores o módulo é refeito; o menu aberto continua aberto.
    pub fn adopt_state(&mut self, old: &Theme) {
        self.open = old.open;
    }

    /// O clique é tratado pela barra (que abre o menu); nada muda no módulo.
    pub fn update(&mut self, _message: Message) -> Task<Message> {
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let color = self.icon_color.unwrap_or(ctx.foreground);
        if self.show_icon {
            menu::icon(&self.icon, self.icon_size, color)
        } else {
            iced::widget::Space::new().into()
        }
    }

    /// Clique abre o menu de temas no monitor da barra, por cima da aparência comum.
    pub fn actions<'a>(&self, ctx: &Context<'a>, element: Element<'a, Message>) -> Element<'a, Message> {
        mouse_area(element)
            .on_press(Message::Open(ctx.output.to_string()))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }
}
