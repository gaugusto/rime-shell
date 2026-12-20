//! Tema de cores: mostra o nome do tema atual; clique abre um menu com todos os temas.
//!
//! O módulo desenha só o botão e o painel do menu. O menu em si (superfície própria, fora
//! da barra, fechada por clique fora ou Esc) é montado pelo `app.rs`, que sabe o monitor e
//! a posição do módulo. A lista é relida ao abrir, então temas novos aparecem sem reiniciar.

use iced::widget::{button, column, container, mouse_area, text};
use iced::{mouse, Background, Border, Color, Element, Font, Length, Task};
use rime_core::reader::Reader;

use super::{Common, Context};

pub const KEYS: &[&str] = &[
    "label",
    "menu-width",
    "menu-radius",
    "menu-background",
    "menu-foreground",
    "menu-border",
    "menu-hover",
    "menu-current",
];

#[derive(Debug, Clone)]
pub enum Message {
    /// Clique no módulo: abre (ou fecha) o menu no monitor `output`. A barra trata isso.
    Open(String),
}

pub struct Theme {
    pub common: Common,
    label: String,
    /// Tema selecionado (o nome aparece em `{theme}` do rótulo e marca o item no menu).
    current: String,
    menu_width: f32,
    menu_radius: f32,
    menu_background: Color,
    menu_foreground: Color,
    menu_border: Color,
    menu_hover: Color,
    menu_current: Color,
}

impl Theme {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        let color = |r: &mut Reader, key: &str, fallback: Color| -> Color {
            r.color_opt(section, key).map(Into::into).unwrap_or(fallback)
        };
        let foreground = common.foreground;
        Self {
            label: r.string(section, "label").unwrap_or_else(|| "{theme}".into()),
            current: rime_core::theme::current_theme(),
            menu_width: r.length(section, "menu-width", 180.0).max(40.0),
            menu_radius: r.length(section, "menu-radius", 6.0),
            menu_background: color(r, "menu-background", Color::BLACK),
            menu_foreground: color(r, "menu-foreground", foreground),
            menu_border: color(r, "menu-border", foreground),
            menu_hover: color(r, "menu-hover", foreground),
            menu_current: color(r, "menu-current", foreground),
            common,
        }
    }

    /// Relê o tema selecionado (depois de uma troca ou recarga das cores).
    pub fn set_current(&mut self, name: String) {
        self.current = name;
    }

    /// O clique é tratado pela barra (que abre o menu); nada muda no módulo.
    pub fn update(&mut self, _message: Message) -> Task<Message> {
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let label = self.label.replace("{theme}", &self.current);
        let label = text(label).size(self.common.font_size).font(ctx.font).color(self.common.foreground);
        mouse_area(label)
            .on_press(Message::Open(ctx.output.to_string()))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }

    /// Painel com a lista de temas, `current` marcado. Clique num tema devolve `Some(nome)`;
    /// clique no painel fora dos itens devolve `None` (não fecha o menu).
    pub fn menu<'a>(&'a self, themes: &[String], current: &str, font: Font) -> Element<'a, Option<String>> {
        let size = self.common.font_size;
        let (hover, fg_current, fg) = (self.menu_hover, self.menu_current, self.menu_foreground);
        let items: Vec<Element<'a, Option<String>>> = themes
            .iter()
            .map(|name| {
                let is_current = name == current;
                let label = if is_current { format!("✓ {name}") } else { format!("   {name}") };
                let text_color = if is_current { fg_current } else { fg };
                let item = text(label).size(size).font(font).color(text_color);
                button(item)
                    .on_press(Some(name.clone()))
                    .padding([4, 8])
                    .width(Length::Fill)
                    .style(move |_, status| button::Style {
                        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                            .then(|| Background::from(hover)),
                        text_color,
                        border: Border { radius: 4.0.into(), ..Border::default() },
                        ..button::Style::default()
                    })
                    .into()
            })
            .collect();
        let (bg, border, radius) = (self.menu_background, self.menu_border, self.menu_radius);
        let panel = container(column(items).spacing(2).width(Length::Fill))
            .padding(6)
            .width(Length::Fixed(self.menu_width))
            .style(move |_| container::Style {
                background: Some(bg.into()),
                text_color: Some(fg),
                border: Border { color: border, width: 1.0, radius: radius.into() },
                ..container::Style::default()
            });
        // Este mouse_area não tem ação: captura o clique no painel e o menu não fecha.
        mouse_area(panel).on_press(None).into()
    }
}
