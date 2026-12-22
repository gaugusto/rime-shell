//! Perfil de aparência: mostra um ícone de controles; clique abre um menu com os perfis (nome e
//! descrição, o atual com ✓). O escolhido vale ao vivo, como o tema.
//!
//! Como no tema, o módulo desenha só o botão (e o texto, se `show-text`). O menu é montado pelo
//! `app.rs`, que sabe o monitor e a posição do módulo.

use iced::widget::{mouse_area, row, svg, text};
use iced::{mouse, Alignment, Color, Element, Task};
use rime_core::profile;
use rime_core::reader::Reader;

use super::menu;
use super::{Common, Context};

/// Chaves próprias do perfil; as do painel (`menu-*`) estão em [`menu::KEYS`].
pub const KEYS: &[&str] = &["icon-size", "show-icon", "icon-color", "icon-position", "show-text", "spacing"];

/// Controles deslizantes (duas barras com os botões): uma cor só, como os outros ícones.
const SLIDERS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 7h10M17 7h4M3 17h4M11 17h10" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/><circle cx="14" cy="7" r="3" fill="none" stroke="black" stroke-width="2"/><circle cx="8" cy="17" r="3" fill="none" stroke="black" stroke-width="2"/></svg>"#;

#[derive(Debug, Clone)]
pub enum Message {
    /// Clique no módulo: abre (ou fecha) o menu no monitor `output`. A barra trata isso.
    Open(String),
}

pub struct Profile {
    pub common: Common,
    icon: svg::Handle,
    icon_size: f32,
    show_icon: bool,
    icon_color: Option<Color>,
    /// Ícone à direita do texto (`icon-position = right`).
    icon_right: bool,
    show_text: bool,
    spacing: f32,
    /// Perfil selecionado, mostrado no texto. Refeito a cada recarga (o perfil muda por ela).
    current: String,
    /// Menu aberto: a barra liga e desliga pelo `set_open`.
    open: bool,
    pub menu: menu::Style,
}

impl Profile {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        let icon_color = r.color_opt(section, "icon-color").map(Into::into);
        let menu = menu::Style::from_conf(r, section, &common);
        Self {
            icon: svg::Handle::from_memory(SLIDERS),
            icon_size: r.length_opt(section, "icon-size").unwrap_or(common.font_size + 3.0).max(6.0),
            show_icon: r.boolean(section, "show-icon", true),
            icon_color,
            icon_right: r.choice(section, "icon-position", &[("left", false), ("right", true)], false),
            show_text: r.boolean(section, "show-text", false),
            spacing: r.length(section, "spacing", 4.0),
            current: profile::current_profile(),
            open: false,
            menu,
            common,
        }
    }

    /// Liga ou desliga o menu aberto (a barra chama ao abrir e ao fechar o menu).
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    /// Selecionado enquanto o menu de perfis está aberto.
    pub fn selected(&self) -> bool {
        self.open
    }

    /// Na recarga o módulo é refeito; o menu aberto continua aberto.
    pub fn adopt_state(&mut self, old: &Profile) {
        self.open = old.open;
    }

    /// Itens do menu: os perfis, com a descrição de cada um.
    pub fn items() -> Vec<menu::Item> {
        profile::list_profiles()
            .into_iter()
            .map(|name| menu::Item { detail: profile::description(&name), name, swatches: Vec::new() })
            .collect()
    }

    /// Perfil atual, para marcar no menu.
    pub fn current() -> String {
        profile::current_profile()
    }

    /// O clique é tratado pela barra (que abre o menu); nada muda no módulo.
    pub fn update(&mut self, _message: Message) -> Task<Message> {
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let color = self.icon_color.unwrap_or(ctx.foreground);
        let mut content = row![].spacing(self.spacing).align_y(Alignment::Center);
        let icon = self.show_icon.then(|| menu::icon::<Message>(&self.icon, self.icon_size, color));
        let label = self.show_text.then(|| {
            text(self.current.clone()).size(self.common.font_size).font(ctx.font).color(ctx.foreground)
        });
        let parts: Vec<Element<'a, Message>> = match (icon, label) {
            (Some(i), Some(t)) if self.icon_right => vec![t.into(), i],
            (Some(i), Some(t)) => vec![i, t.into()],
            (Some(i), None) => vec![i],
            (None, Some(t)) => vec![t.into()],
            (None, None) => Vec::new(),
        };
        for part in parts {
            content = content.push(part);
        }
        content.into()
    }

    /// Clique abre o menu de perfis no monitor da barra, por cima da aparência comum (a área
    /// clicável é a destacada, com o padding dela).
    pub fn actions<'a>(&self, ctx: &Context<'a>, element: Element<'a, Message>) -> Element<'a, Message> {
        mouse_area(element)
            .on_press(Message::Open(ctx.output.to_string()))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }
}
