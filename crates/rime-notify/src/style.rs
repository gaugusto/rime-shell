//! Opções e aparência do rime-notify, a partir do `.conf` e da paleta compartilhada.

use std::time::Duration;

use iced::alignment::{Horizontal, Vertical};
use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::value::{Corners, Shadow, Sides};
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

use crate::notification::Urgency;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Position {
    pub fn is_top(self) -> bool {
        matches!(self, Position::TopLeft | Position::Top | Position::TopRight)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    Overlay,
    Top,
}

/// Lado de um elemento (ícone, faixa de destaque).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub color: Color,
    pub size: f32,
    pub font: Font,
    pub align: Horizontal,
}

/// Aparência de um popup numa urgência: caixa, borda, cor do resumo e faixa de destaque.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub background: Color,
    pub border: Color,
    pub border_width: f32,
    /// Cor do resumo nesta urgência.
    pub foreground: Color,
    /// Largura da faixa de destaque (0 = sem).
    pub accent_width: f32,
    pub accent: Color,
    pub accent_side: Side,
}

#[derive(Debug, Clone, Copy)]
pub struct Icon {
    pub size: f32,
    pub side: Side,
    pub radius: f32,
    pub align: Vertical,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub text: TextStyle,
    pub background: Color,
    pub hover: Color,
    pub radius: f32,
    pub padding: Sides,
    /// Espaço entre os botões.
    pub spacing: f32,
    /// Borda (`None` = sem borda).
    pub border: Option<Color>,
    pub border_width: f32,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub position: Position,
    pub layer: LayerKind,
    /// Distância das bordas da tela; `top`/`bottom` valem na vertical, `left`/`right` na horizontal.
    pub margin: Sides,
    pub gap: f32,
    pub width: f32,
    pub max_visible: usize,
    pub newest_on_top: bool,
    pub timeout: Duration,
    pub timeout_low: Duration,
    pub timeout_critical: Duration,
    pub pause_on_hover: bool,
    pub dnd_critical: bool,
    pub show_app_name: bool,
    pub max_summary_lines: usize,
    pub max_body_lines: usize,
    pub icons: bool,
    pub icon: Icon,
    pub low: Look,
    pub normal: Look,
    pub critical: Look,
    pub radius: Corners,
    pub padding: Sides,
    /// Entre o ícone e o texto.
    pub spacing: f32,
    /// Entre o resumo, o corpo e o nome do app.
    pub text_gap: f32,
    /// Entre o conteúdo e a linha de ações.
    pub actions_gap: f32,
    pub shadow: Option<Shadow>,
    pub app_name: TextStyle,
    pub summary: TextStyle,
    pub body: TextStyle,
    pub action: Action,
    pub center: Center,
}

/// Central de notificações.
/// Barra de rolagem da lista da central. `color` e `track` vazios = os do iced (`None`).
#[derive(Debug, Clone, Copy)]
pub struct Scrollbar {
    pub width: f32,
    pub radius: f32,
    pub color: Option<Color>,
    pub track: Option<Color>,
}

#[derive(Debug, Clone)]
pub struct Center {
    pub history: usize,
    pub width: f32,
    pub margin: Sides,
    /// Lado da tela onde o painel fica (`None` = o lado do popup).
    pub position: Option<Horizontal>,
    /// `false`: painel da altura da tela; `true`: ajustado ao conteúdo, até `max_height` (0 = sem limite).
    pub auto_height: bool,
    pub max_height: f32,
    /// Barra de rolagem da lista da central.
    pub scrollbar: Scrollbar,
    pub padding: Sides,
    pub gap: f32,
    pub header_gap: f32,
    pub header_spacing: f32,
    /// Entre o título e o contador.
    pub title_gap: f32,
    pub background: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: Corners,
    pub shadow: Option<Shadow>,
    /// Véu atrás do painel (`None` = transparente).
    pub backdrop: Option<Color>,
    pub dnd_background: Color,
    pub dnd_foreground: Color,
    pub item: Item,
    pub title: TextStyle,
    pub title_text: String,
    pub clear_text: String,
    pub dnd_text: String,
    pub empty_text: String,
    pub show_count: bool,
    pub count_text: String,
    pub count_one_text: String,
    pub count: TextStyle,
    pub time: TextStyle,
    pub close: Close,
    pub item_header_spacing: f32,
    pub item_spacing: f32,
}

/// Cartão de cada item: o que não está definido vem do popup da urgência do item.
#[derive(Debug, Clone, Copy, Default)]
pub struct Item {
    pub background: Option<Color>,
    pub border: Option<Color>,
    pub border_width: Option<f32>,
    pub radius: Option<Corners>,
    pub padding: Option<Sides>,
}

/// Botão × de cada item.
#[derive(Debug, Clone, Copy)]
pub struct Close {
    pub show: bool,
    pub size: f32,
    pub color: Color,
}

pub fn all(v: f32) -> Sides {
    Sides { top: v, right: v, bottom: v, left: v }
}

pub fn all_corners(v: f32) -> Corners {
    Corners { top_left: v, top_right: v, bottom_right: v, bottom_left: v }
}

impl Settings {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let g = "general";
        let base = iced_ext::font(conf.get(g, "font"));
        let fg: Color = rime_core::Color::WHITE.into();

        let text = |r: &mut Reader, section: &str, size: f32, weight: u16, color: Color| TextStyle {
            color: r.color_opt(section, "color").map(Into::into).unwrap_or(color),
            size: r.length(section, "font-size", size).max(6.0),
            font: Font { weight: iced_ext::weight(r.font_weight(section, "font-weight", weight)), ..family(conf, section, base) },
            align: align(r, section, Horizontal::Left),
        };

        // Popup: a base em [popup]; cada urgência só sobrescreve o que definir.
        let p = "popup";
        let summary = text(&mut r, "summary", 15.0, 600, fg);
        let base_look = Look {
            background: r.color_opt(p, "background").map_or(Color::TRANSPARENT, Into::into),
            border: r.color_opt(p, "border").map_or(Color::TRANSPARENT, Into::into),
            border_width: r.length(p, "border-width", 1.0),
            foreground: summary.color,
            accent_width: r.length(p, "accent-width", 0.0),
            accent: r.color(p, "accent-color", rime_core::Color::WHITE).into(),
            accent_side: side(&mut r, p, "accent-side", Side::Left),
        };
        let look = |r: &mut Reader, section: &str| Look {
            background: r.color_opt(section, "background").map(Into::into).unwrap_or(base_look.background),
            border: r.color_opt(section, "border").map(Into::into).unwrap_or(base_look.border),
            border_width: r.length_opt(section, "border-width").unwrap_or(base_look.border_width),
            foreground: r.color_opt(section, "foreground").map(Into::into).unwrap_or(base_look.foreground),
            accent_width: r.length_opt(section, "accent-width").unwrap_or(base_look.accent_width),
            accent: r.color_opt(section, "accent-color").map(Into::into).unwrap_or(base_look.accent),
            accent_side: side_opt(r, section, "accent-side").unwrap_or(base_look.accent_side),
        };
        let low = look(&mut r, "popup.low");
        let critical = look(&mut r, "popup.critical");

        let c = "center";
        let item = Item {
            background: r.color_opt("center.item", "background").map(Into::into),
            border: r.color_opt("center.item", "border").map(Into::into),
            border_width: r.length_opt("center.item", "border-width"),
            radius: opt_corners(&mut r, "center.item", "radius"),
            padding: opt_sides(&mut r, "center.item", "padding"),
        };
        let center = Center {
            history: r.integer(c, "history", 1..=1000, 100) as usize,
            width: r.length(c, "width", 420.0).max(200.0),
            margin: r.sides(c, "margin", all(12.0)),
            position: match r.conf.get(c, "position").map(str::trim) {
                None | Some("") => None,
                Some(_) => Some(r.choice(
                    c,
                    "position",
                    &[("left", Horizontal::Left), ("center", Horizontal::Center), ("right", Horizontal::Right)],
                    Horizontal::Left,
                )),
            },
            auto_height: r.boolean(c, "auto-height", false),
            max_height: r.length(c, "max-height", 0.0),
            scrollbar: Scrollbar {
                width: r.length(c, "scrollbar-width", 10.0),
                radius: r.length(c, "scrollbar-radius", 0.0),
                color: r.color_opt(c, "scrollbar-color").map(Into::into),
                track: r.color_opt(c, "scrollbar-track").map(Into::into),
            },
            padding: r.sides(c, "padding", all(12.0)),
            gap: r.length(c, "gap", 8.0),
            header_gap: r.length(c, "header-gap", 12.0),
            title_gap: r.length("center.title", "gap", 2.0),
            header_spacing: r.length(c, "header-spacing", 8.0),
            background: r.color_opt(c, "background").map_or(Color::TRANSPARENT, Into::into),
            border: r.color_opt(c, "border").map_or(Color::TRANSPARENT, Into::into),
            border_width: r.length(c, "border-width", 1.0),
            radius: r.corners(c, "radius", all_corners(12.0)),
            shadow: r.shadow(c),
            backdrop: r.color_opt(c, "backdrop").map(Into::into),
            dnd_background: r.color_opt(c, "dnd-background").map_or(Color::TRANSPARENT, Into::into),
            dnd_foreground: r.color(c, "dnd-foreground", rime_core::Color::BLACK).into(),
            item,
            title: text(&mut r, "center.title", 16.0, 600, fg),
            title_text: text_of(conf, c, "title-text", "Notificações"),
            clear_text: text_of(conf, c, "clear-text", "Limpar tudo"),
            dnd_text: text_of(conf, c, "dnd-text", "Não perturbe"),
            empty_text: text_of(conf, c, "empty-text", "Nenhuma notificação"),
            show_count: r.boolean(c, "show-count", true),
            count_text: text_of(conf, c, "count-text", "{n} notificações"),
            count_one_text: text_of(conf, c, "count-one-text", "1 notificação"),
            count: text(&mut r, "center.count", 11.0, 400, rime_core::Color::WHITE.into()),
            time: text(&mut r, "center.time", 11.0, 400, rime_core::Color::WHITE.into()),
            close: Close {
                show: r.boolean("center.close", "show", true),
                size: r.length("center.close", "font-size", 15.0).max(6.0),
                color: r.color("center.close", "color", rime_core::Color::WHITE).into(),
            },
            item_header_spacing: r.length("center.item", "header-spacing", 6.0),
            item_spacing: r.length("center.item", "spacing", 4.0),
        };

        Self {
            position: r.choice(
                g,
                "position",
                &[
                    ("top-left", Position::TopLeft),
                    ("top", Position::Top),
                    ("top-right", Position::TopRight),
                    ("bottom-left", Position::BottomLeft),
                    ("bottom", Position::Bottom),
                    ("bottom-right", Position::BottomRight),
                ],
                Position::TopRight,
            ),
            layer: r.choice(g, "layer", &[("overlay", LayerKind::Overlay), ("top", LayerKind::Top)], LayerKind::Overlay),
            margin: r.sides(g, "margin", all(12.0)),
            gap: r.length(g, "gap", 8.0),
            width: r.length(g, "width", 380.0).max(150.0),
            max_visible: r.integer(g, "max-visible", 1..=20, 5) as usize,
            newest_on_top: r.boolean(g, "newest-on-top", true),
            timeout: r.duration(g, "timeout", Duration::from_secs(5)),
            timeout_low: r.duration(g, "timeout-low", Duration::from_secs(3)),
            timeout_critical: r.duration(g, "timeout-critical", Duration::ZERO),
            pause_on_hover: r.boolean(g, "pause-on-hover", true),
            dnd_critical: r.boolean(g, "dnd-critical", true),
            show_app_name: r.boolean(g, "show-app-name", true),
            max_summary_lines: r.integer(g, "max-summary-lines", 1..=10, 2) as usize,
            max_body_lines: r.integer(g, "max-body-lines", 0..=30, 4) as usize,
            icons: r.boolean("icon", "enabled", true),
            icon: Icon {
                size: r.length("icon", "size", 48.0).max(8.0),
                side: side(&mut r, "icon", "position", Side::Left),
                radius: r.length("icon", "radius", 0.0),
                align: vertical(&mut r, "icon", "align", Vertical::Top),
            },
            low,
            normal: base_look,
            critical,
            radius: r.corners(p, "radius", all_corners(10.0)),
            padding: r.sides(p, "padding", all(12.0)),
            spacing: r.length(p, "spacing", 12.0),
            text_gap: r.length(p, "text-gap", 2.0),
            actions_gap: r.length(p, "actions-gap", 8.0),
            shadow: r.shadow(p),
            app_name: text(&mut r, "app-name", 11.0, 400, fg),
            summary,
            body: text(&mut r, "body", 13.0, 400, fg),
            action: Action {
                text: TextStyle {
                    color: r.color_opt("action", "foreground").map(Into::into).unwrap_or(fg),
                    size: r.length("action", "font-size", 13.0).max(6.0),
                    font: Font { weight: iced_ext::weight(r.font_weight("action", "font-weight", 400)), ..family(conf, "action", base) },
                    align: Horizontal::Center,
                },
                background: r.color_opt("action", "background").map_or(Color::TRANSPARENT, Into::into),
                hover: r.color_opt("action", "hover-background").map_or(Color::TRANSPARENT, Into::into),
                radius: r.length("action", "radius", 6.0),
                padding: r.sides("action", "padding", Sides { top: 4.0, right: 10.0, bottom: 4.0, left: 10.0 }),
                spacing: r.length("action", "spacing", 8.0),
                border: r.color_opt("action", "border").map(Into::into),
                border_width: r.length("action", "border-width", 1.0),
            },
            center,
        }
    }

    pub fn timeout_for(&self, urgency: Urgency) -> Duration {
        match urgency {
            Urgency::Low => self.timeout_low,
            Urgency::Normal => self.timeout,
            Urgency::Critical => self.timeout_critical,
        }
    }

    /// Aparência do popup da urgência.
    pub fn look(&self, urgency: Urgency) -> &Look {
        match urgency {
            Urgency::Low => &self.low,
            Urgency::Normal => &self.normal,
            Urgency::Critical => &self.critical,
        }
    }

    /// Cartão de um item da central: o popup da urgência, com as partes de `[center.item]` definidas.
    pub fn item_card(&self, urgency: Urgency) -> (Look, Corners, Sides) {
        let look = *self.look(urgency);
        let i = &self.center.item;
        let look = Look {
            background: i.background.unwrap_or(look.background),
            border: i.border.unwrap_or(look.border),
            border_width: i.border_width.unwrap_or(look.border_width),
            ..look
        };
        (look, i.radius.unwrap_or(self.radius), i.padding.unwrap_or(self.padding))
    }
}

/// Família de um texto: a da seção (`font`, se definida), senão a do programa.
fn family(conf: &Conf, section: &str, base: Font) -> Font {
    match conf.get(section, "font").map(str::trim).filter(|f| !f.is_empty()) {
        Some(_) => iced_ext::font(conf.get(section, "font")),
        None => base,
    }
}

/// Alinhamento horizontal de um texto (`align = left|center|right`).
fn align(r: &mut Reader, section: &str, fallback: Horizontal) -> Horizontal {
    r.choice(
        section,
        "align",
        &[("left", Horizontal::Left), ("center", Horizontal::Center), ("right", Horizontal::Right)],
        fallback,
    )
}

fn side(r: &mut Reader, section: &str, key: &str, fallback: Side) -> Side {
    r.choice(section, key, &[("left", Side::Left), ("right", Side::Right)], fallback)
}

/// Lado opcional: vazio = não definido.
fn side_opt(r: &mut Reader, section: &str, key: &str) -> Option<Side> {
    if r.conf.get(section, key).is_some_and(|v| v.trim().is_empty()) {
        return None;
    }
    Some(side(r, section, key, Side::Left))
}

fn vertical(r: &mut Reader, section: &str, key: &str, fallback: Vertical) -> Vertical {
    r.choice(
        section,
        key,
        &[("top", Vertical::Top), ("center", Vertical::Center), ("bottom", Vertical::Bottom)],
        fallback,
    )
}

/// Texto da interface; a chave vazia vale como vazio (não cai no padrão).
fn text_of(conf: &Conf, section: &str, key: &str, fallback: &str) -> String {
    conf.get(section, key).map(|v| v.trim().to_string()).unwrap_or_else(|| fallback.to_string())
}

/// Lados opcionais: vazio = não definido.
fn opt_sides(r: &mut Reader, section: &str, key: &str) -> Option<Sides> {
    if r.conf.get(section, key).is_none_or(|v| v.trim().is_empty()) {
        return None;
    }
    Some(r.sides(section, key, all(0.0)))
}

/// Cantos opcionais: vazio = não definido.
fn opt_corners(r: &mut Reader, section: &str, key: &str) -> Option<Corners> {
    if r.conf.get(section, key).is_none_or(|v| v.trim().is_empty()) {
        return None;
    }
    Some(r.corners(section, key, all_corners(0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str) -> (Settings, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let palette = Palette::from_conf(&Conf::parse(DEFAULT_COLORS, "colors", &mut d), &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let u = Conf::parse(user, "user", &mut d);
        u.warn_unknown_against(&conf, &mut d);
        conf.merge(u);
        (Settings::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn defaults_are_clean() {
        let (s, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.position, Position::TopRight);
        assert_eq!(s.timeout_for(Urgency::Critical), Duration::ZERO);
        assert_eq!(s.critical.border, s.normal.border);
        assert_eq!(s.summary.font.weight, iced::font::Weight::Semibold);
        assert_eq!(s.center.history, 100);
        assert_eq!(s.center.title.font.weight, iced::font::Weight::Semibold);
        assert_eq!(s.margin.top, 12.0);
        assert!(s.shadow.is_none());
        assert_eq!(s.center.title_text, "Notificações");
    }

    #[test]
    fn margem_da_central_aceita_um_dois_ou_quatro_valores() {
        let (s, d) = build("[center]\nmargin = 8\n");
        assert_eq!(d.messages().len(), 0, "{:?}", d.messages());
        assert_eq!((s.center.margin.top, s.center.margin.left), (8.0, 8.0));
        let (s, _) = build("[center]\nmargin = 8 16\n");
        assert_eq!((s.center.margin.top, s.center.margin.right, s.center.margin.left), (8.0, 16.0, 16.0));
        let (s, _) = build("[center]\nmargin = 1 2 3 4\n");
        assert_eq!((s.center.margin.top, s.center.margin.right, s.center.margin.bottom, s.center.margin.left), (1.0, 2.0, 3.0, 4.0));
    }

    #[test]
    fn user_values() {
        let (s, d) = build("[general]\nposition = bottom\ntimeout = 10s\nmax-visible = 99\n");
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert_eq!(s.position, Position::Bottom);
        assert_eq!(s.timeout, Duration::from_secs(10));
        assert_eq!(s.max_visible, 5);
    }

    #[test]
    fn margem_com_dois_valores_e_cantos_com_quatro() {
        let (s, d) = build("[general]\nmargin = 8 16\n[popup]\nradius = 1 2 3 4\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!((s.margin.top, s.margin.left), (8.0, 16.0));
        assert_eq!(s.radius.bottom_right, 3.0);
    }

    #[test]
    fn urgencia_so_sobrescreve_o_que_define() {
        let (s, d) = build("[popup]\nborder-width = 3\n[popup.low]\nforeground = accent\naccent-width = 4\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.low.border_width, 3.0);
        assert_eq!(s.low.accent_width, 4.0);
        assert_eq!(s.normal.accent_width, 0.0);
    }

    #[test]
    fn sombra_so_com_cor() {
        let (s, _) = build("[popup]\nshadow = background\nshadow-blur = 20\nshadow-offset = 4 0\n");
        let sh = s.shadow.expect("sombra");
        assert_eq!(sh.blur, 20.0);
        assert_eq!(sh.extent().bottom, 24.0);
    }

    #[test]
    fn chave_nova_invalida_avisa() {
        let (_, d) = build("[popup]\nradius = dois\n");
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
    }

    #[test]
    fn barra_de_rolagem_padrao_e_personalizada() {
        let (s, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.center.scrollbar.width, 10.0);
        assert_eq!(s.center.scrollbar.radius, 0.0);
        assert!(s.center.scrollbar.color.is_none());
        assert!(s.center.scrollbar.track.is_none());
        let (s, d) = build("[center]\nscrollbar-width = 4\nscrollbar-radius = 2\nscrollbar-color = muted\nscrollbar-track = transparent\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.center.scrollbar.width, 4.0);
        assert_eq!(s.center.scrollbar.radius, 2.0);
        assert!(s.center.scrollbar.color.is_some());
        assert_eq!(s.center.scrollbar.track.map(|c| c.a), Some(0.0));
    }

    #[test]
    fn fundo_vazio_e_transparente() {
        let (s, d) = build("[popup]\nbackground = \"\"\nborder = \"\"\n[center]\nbackground = \"\"\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.normal.background.a, 0.0);
        assert_eq!(s.normal.border.a, 0.0);
        assert_eq!(s.center.background.a, 0.0);
        let (s, _) = build("");
        assert_eq!(s.normal.background.a, 1.0, "o padrão continua opaco");
    }
}
