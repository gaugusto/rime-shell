//! Tema de cores: mostra um ícone de "trocar tema"; clique abre um menu com todos os temas.
//!
//! O módulo desenha só o botão e o painel do menu. O menu em si (superfície própria, fora
//! da barra, fechada por clique fora ou Esc) é montado pelo `app.rs`, que sabe o monitor e
//! a posição do módulo. A lista é relida ao abrir, então temas novos aparecem sem reiniciar.

use iced::widget::{button, column, container, mouse_area, row, svg, text, Space};
use iced::{mouse, Alignment, Background, Border, Color, Element, Font, Length, Task};
use rime_core::reader::Reader;
use rime_core::Palette;

use super::{Common, Context};

/// Ícone de paleta de pintor (uma cor só: a cor vem da chave `foreground`).
const PALETTE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill-rule="evenodd" d="M12 2.5C6.8 2.5 2.5 6.6 2.5 11.7c0 3.1 2.2 5.3 5 5.3h1.6c.9 0 1.5.7 1.5 1.5 0 .4-.2.8-.4 1.1-.3.4-.4.8-.4 1.2 0 .9.7 1.7 1.7 1.7 5.3 0 9.5-4.3 9.5-9.6C21.5 6.4 17.2 2.5 12 2.5zM6 10a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM9 6.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM13.5 6.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM15 10.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z"/></svg>"#;

pub const KEYS: &[&str] = &[
    "icon-size",
    "foreground",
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

/// Cores da prévia de cada tema, na ordem de [`PREVIEW_KEYS`]: quadradinhos ao lado do nome.
pub const PREVIEW_KEYS: [&str; 6] = ["background", "accent", "accent-alt", "success", "warning", "error"];

/// Um item do menu: o nome do tema e as cores da prévia. Carregado ao abrir o menu
/// (veja [`ThemeEntry::load`]), não a cada desenho.
pub struct ThemeEntry {
    pub name: String,
    pub swatches: [Color; 6],
}

impl ThemeEntry {
    /// Lê as cores do tema `name`; cor que o tema não tem vira transparente.
    pub fn load(name: String) -> Self {
        let palette = Palette::preview(&name);
        let swatches = PREVIEW_KEYS.map(|key| {
            palette.as_ref().and_then(|p| p.get(key)).map(Into::into).unwrap_or(Color::TRANSPARENT)
        });
        Self { name, swatches }
    }
}

pub struct Theme {
    pub common: Common,
    icon: svg::Handle,
    icon_size: f32,
    icon_color: Color,
    /// Tema selecionado (marcado com ✓ no menu).
    current: String,
    /// Menu aberto: a barra liga e desliga pelo `set_open` ao abrir e fechar o menu.
    open: bool,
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
            icon: svg::Handle::from_memory(PALETTE),
            icon_size: r.length_opt(section, "icon-size").unwrap_or(common.font_size + 3.0).max(6.0),
            icon_color: color(r, "foreground", foreground),
            current: rime_core::theme::current_theme(),
            open: false,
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
        let color = self.icon_color;
        let icon = svg(self.icon.clone())
            .width(self.icon_size)
            .height(self.icon_size)
            .style(move |_, _| svg::Style { color: Some(color) });
        mouse_area(icon)
            .on_press(Message::Open(ctx.output.to_string()))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }

    /// Painel com a lista de temas, `current` marcado. Clique num tema devolve `Some(nome)`;
    /// clique no painel fora dos itens devolve `None` (não fecha o menu).
    pub fn menu<'a>(&'a self, themes: &[ThemeEntry], current: &str, font: Font) -> Element<'a, Option<String>> {
        let size = self.common.font_size;
        let (hover, fg_current, fg) = (self.menu_hover, self.menu_current, self.menu_foreground);
        let (bg, border, radius) = (self.menu_background, self.menu_border, self.menu_radius);
        // Quadradinho de prévia: cor do tema, borda `menu-border` (aparece sobre o painel).
        let side = size * 0.9;
        let square = move |color: Color| -> Element<'a, Option<String>> {
            container(Space::new().width(side).height(side))
                .style(move |_| container::Style {
                    background: Some(color.into()),
                    border: Border { color: border, width: 1.0, radius: 2.0.into() },
                    ..container::Style::default()
                })
                .into()
        };
        let items: Vec<Element<'a, Option<String>>> = themes
            .iter()
            .map(|entry| {
                let name = &entry.name;
                let is_current = name == current;
                let text_color = if is_current { fg_current } else { fg };
                // Célula de largura fixa para a marca: os nomes começam na mesma coluna,
                // com ou sem ✓ (a fonte é proporcional, então espaços não bastam).
                let mark = text(if is_current { "✓" } else { "" }).size(size).font(font).color(text_color);
                let mark = container(mark).width(Length::Fixed(size * 1.2));
                let name_text = text(name.clone()).size(size).font(font).color(text_color);
                let squares: Vec<Element<'a, Option<String>>> = entry.swatches.iter().map(|c| square(*c)).collect();
                let swatches = row(squares).spacing(3);
                let item = row![mark, name_text, Space::new().width(Length::Fill), swatches]
                    .align_y(Alignment::Center);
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
