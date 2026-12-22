//! Painel de escolha usado pelos módulos de tema e de perfil: uma lista de itens, o atual com
//! uma marca, clique num item devolve o nome. As chaves `menu-*` valem para os dois módulos (cada
//! um as lê da própria seção). O menu em si (superfície própria, fora da barra) é montado pelo
//! `app.rs`; aqui só se desenha o painel.

use iced::widget::{button, column, container, mouse_area, row, svg, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Vector};
use rime_core::reader::Reader;
use rime_core::value::{self, Shadow as BoxShadow, Sides};

use super::{model_value, palette_color, Common};

/// Chaves do painel, iguais nos módulos de tema e de perfil.
pub const KEYS: &[&str] = &[
    "menu-width",
    "menu-radius",
    "menu-padding",
    "menu-spacing",
    "menu-background",
    "menu-foreground",
    "menu-border",
    "menu-border-width",
    "menu-hover",
    "menu-current",
    "menu-current-mark",
    "menu-font-size",
    "menu-item-padding",
    "menu-item-radius",
    "menu-gap",
    "menu-shadow",
    "menu-shadow-blur",
    "menu-shadow-offset",
];

/// Um item do painel: nome, texto menor embaixo (opcional) e as cores da prévia (vazio = sem).
#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub detail: Option<String>,
    pub swatches: Vec<Color>,
}

/// Aparência do painel, lida da seção do módulo.
#[derive(Debug, Clone)]
pub struct Style {
    pub width: f32,
    /// Cantos do painel, em pixels.
    pub radius: f32,
    pub padding: Sides,
    /// Espaço entre os itens.
    pub spacing: f32,
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    pub border_width: f32,
    /// Item sob o ponteiro.
    pub hover: Color,
    /// Cor do item atual (com a marca).
    pub current: Color,
    /// Marca do item atual (vazio = sem marca; a coluna continua reservada).
    pub current_mark: String,
    pub font_size: f32,
    pub item_padding: Sides,
    pub item_radius: f32,
    /// Quadradinhos de prévia: cantos, lado (sem valor = 0,9 da fonte) e distância entre eles, em pixels.
    pub swatch_radius: f32,
    pub swatch_size: Option<f32>,
    pub swatch_spacing: f32,
    /// Distância entre a barra e o painel, além da altura e da margem da barra.
    pub gap: f32,
    pub shadow: Option<BoxShadow>,
}

impl Style {
    /// Lê as chaves `menu-*` de `section`. `common` dá a fonte e as cores padrão.
    pub fn from_conf(r: &mut Reader, section: &str, common: &Common) -> Self {
        let palette = r.palette;
        let color = |v: &str| palette_color(palette, v);
        let key_color = |r: &mut Reader, key: &str, fallback: Color| -> Color {
            model_value(r, section, "", key, color).flatten().unwrap_or(fallback)
        };
        let foreground = key_color(r, "menu-foreground", common.foreground);
        // Vazio = o tamanho da barra.
        let font_size = model_value(r, section, "", "menu-font-size", |v| {
            if v.trim().is_empty() { Ok(None) } else { value::length(v).map(Some) }
        })
        .flatten()
        .unwrap_or(common.font_size)
        .max(6.0);
        Self {
            width: r.length(section, "menu-width", 180.0).max(40.0),
            radius: r.length(section, "menu-radius", 6.0),
            padding: r.sides(section, "menu-padding", Sides { top: 6.0, right: 6.0, bottom: 6.0, left: 6.0 }),
            spacing: r.length(section, "menu-spacing", 2.0),
            background: key_color(r, "menu-background", Color::BLACK),
            foreground,
            border: key_color(r, "menu-border", foreground),
            border_width: r.length(section, "menu-border-width", 1.0),
            hover: key_color(r, "menu-hover", foreground),
            current: key_color(r, "menu-current", foreground),
            current_mark: r.string(section, "menu-current-mark").unwrap_or_else(|| "✓".into()),
            font_size,
            item_padding: r.sides(section, "menu-item-padding", Sides { top: 4.0, right: 8.0, bottom: 4.0, left: 8.0 }),
            item_radius: r.length(section, "menu-item-radius", 4.0),
            swatch_radius: 2.0,
            swatch_size: None,
            swatch_spacing: 3.0,
            gap: r.length(section, "menu-gap", 4.0),
            shadow: menu_shadow(r, section),
        }
    }

    /// Cópia com os quadradinhos de prévia do tema: raio, lado (`None` = 0,9 da fonte) e distância.
    pub fn with_swatches(mut self, radius: f32, size: Option<f32>, spacing: f32) -> Self {
        self.swatch_radius = radius;
        self.swatch_size = size;
        self.swatch_spacing = spacing;
        self
    }
}

/// Sombra do painel: `menu-shadow` (cor), `menu-shadow-blur` e `menu-shadow-offset`.
fn menu_shadow(r: &mut Reader, section: &str) -> Option<BoxShadow> {
    r.shadow_prefixed(section, "menu-shadow")
}

/// Painel com os itens; `current` marcado. Clique num item devolve `Some(nome)`; clique no painel
/// fora dos itens devolve `None` (não fecha o menu).
pub fn panel<'a>(style: &Style, items: &[Item], current: &str, font: Font) -> Element<'a, Option<String>> {
    let size = style.font_size;
    let (hover, fg_current, fg) = (style.hover, style.current, style.foreground);
    let (border, swatch_radius) = (style.border, style.swatch_radius);
    let swatch_spacing = style.swatch_spacing;
    let (item_radius, item_padding) = (style.item_radius, style.item_padding);
    // Quadradinho de prévia: cor do tema, borda `menu-border` (aparece sobre o painel).
    let side = style.swatch_size.unwrap_or(size * 0.9);
    let square = move |color: Color| -> Element<'a, Option<String>> {
        container(Space::new().width(side).height(side))
            .style(move |_| container::Style {
                background: Some(color.into()),
                border: Border { color: border, width: 1.0, radius: swatch_radius.into() },
                ..container::Style::default()
            })
            .into()
    };
    let rows: Vec<Element<'a, Option<String>>> = items
        .iter()
        .map(|item| {
            let is_current = item.name == current;
            let text_color = if is_current { fg_current } else { fg };
            // Célula de largura fixa para a marca: os nomes começam na mesma coluna, com ou sem
            // marca (a fonte é proporcional, então espaços não bastam).
            let mark = if is_current { style.current_mark.clone() } else { String::new() };
            let mark = container(text(mark).size(size).font(font).color(text_color)).width(Length::Fixed(size * 1.2));
            // O nome ocupa o espaço que sobra, sem quebrar linha, e é cortado no fim; as prévias
            // têm largura garantida.
            let name = container(
                text(item.name.clone())
                    .size(size)
                    .font(font)
                    .color(text_color)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .width(Length::Fill)
            .clip(true);
            let squares: Vec<Element<'a, Option<String>>> = item.swatches.iter().map(|c| square(*c)).collect();
            // Folga fixa entre o nome (que pode ser cortado) e as prévias.
            let head = row![mark, name, Space::new().width(Length::Fixed(6.0)), row(squares).spacing(swatch_spacing)]
                .align_y(Alignment::Center);
            let body: Element<'a, Option<String>> = match &item.detail {
                Some(detail) => column![
                    head,
                    row![
                        // Mesma largura da coluna da marca: a descrição fica sob o nome.
                        Space::new().width(Length::Fixed(size * 1.2)),
                        text(detail.clone()).size(size * 0.85).font(font).color(fg.scale_alpha(0.7)),
                    ]
                ]
                .into(),
                None => head.into(),
            };
            button(body)
                .on_press(Some(item.name.clone()))
                .padding(Padding::from(item_padding))
                .width(Length::Fill)
                .style(move |_, status| button::Style {
                    background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                        .then(|| Background::from(hover)),
                    text_color,
                    border: Border { radius: item_radius.into(), ..Border::default() },
                    ..button::Style::default()
                })
                .into()
        })
        .collect();
    let (bg, radius, width, border_width) = (style.background, style.radius, style.width, style.border_width);
    let shadow = style.shadow.map(|s| Shadow {
        color: s.color.into(),
        offset: Vector::new(s.offset[1], s.offset[0]),
        blur_radius: s.blur,
    });
    let panel = container(column(rows).spacing(style.spacing).width(Length::Fill))
        .padding(Padding::from(style.padding))
        .width(Length::Fixed(width))
        .style(move |_| container::Style {
            background: Some(bg.into()),
            text_color: Some(fg),
            border: Border { color: border, width: border_width, radius: radius.into() },
            shadow: shadow.unwrap_or_default(),
            ..container::Style::default()
        });
    // Este mouse_area não tem ação: captura o clique no painel e o menu não fecha.
    mouse_area(panel).on_press(None).into()
}

/// Ícone de um módulo de menu: cor e tamanho. Usado pelos módulos de tema e de perfil.
pub fn icon<'a, M: 'a>(handle: &svg::Handle, size: f32, color: Color) -> Element<'a, M> {
    svg(handle.clone()).width(size).height(size).style(move |_, _| svg::Style { color: Some(color) }).into()
}
