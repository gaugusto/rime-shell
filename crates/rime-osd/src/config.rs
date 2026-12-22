//! Opções e aparência do rime-osd, a partir do `.conf` e da paleta compartilhada.

use std::time::Duration;

use iced::{Color, Font};
use rime_core::reader::Reader;
use rime_core::value::{Corners, Placement, Shadow, Sides};
use rime_core::{iced_ext, Conf, Diagnostics, Palette};

/// Bordas da tela às quais o OSD se prende (a âncora do layer-shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
}

/// Bordas presas de cada posição. O centro não se prende a nenhuma: o compositor centraliza.
pub fn edges(p: Placement) -> Edges {
    let (top, bottom, left, right) = match p {
        Placement::TopLeft => (true, false, true, false),
        Placement::Top => (true, false, false, false),
        Placement::TopRight => (true, false, false, true),
        Placement::Left => (false, false, true, false),
        Placement::Center => (false, false, false, false),
        Placement::Right => (false, false, false, true),
        Placement::BottomLeft => (false, true, true, false),
        Placement::Bottom => (false, true, false, false),
        Placement::BottomRight => (false, true, false, true),
    };
    Edges { top, right, bottom, left }
}

/// Margens (topo, direita, baixo, esquerda) da superfície para o cartão ficar a `margin` das bordas
/// presas. A folga da sombra (`extent`) sai da margem: o cartão fica onde ficaria sem sombra.
pub fn surface_margins(edges: Edges, margin: Sides, extent: Sides) -> [i32; 4] {
    let pick = |on: bool, m: f32, e: f32| if on { (m - e).round() as i32 } else { 0 };
    [
        pick(edges.top, margin.top, extent.top),
        pick(edges.right, margin.right, extent.right),
        pick(edges.bottom, margin.bottom, extent.bottom),
        pick(edges.left, margin.left, extent.left),
    ]
}

/// Eixo do OSD: barra na horizontal (padrão) ou na vertical, com ícone em cima e porcentagem embaixo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

/// Quais monitores recebem o brilho.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Outputs {
    /// Todos os monitores com DDC/CI que foram casados com uma saída conectada.
    All,
    /// Nenhum: o brilho é só simulado (útil para testar o OSD sem mexer no monitor).
    None,
    /// Só estas saídas (ex.: `DP-1`, `DP-2`).
    List(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub timeout: Duration,
    pub position: Placement,
    /// Distância das bordas presas: `top`/`bottom` na vertical, `left`/`right` na horizontal.
    pub margin: Sides,
    /// Saída onde o OSD aparece; `None` = a que tem o foco no niri.
    pub monitor: Option<String>,
    pub window: Window,
    pub bar: Bar,
    pub volume: Volume,
    pub brightness: Brightness,
}

#[derive(Debug, Clone)]
pub struct Window {
    pub orientation: Orientation,
    pub width: f32,
    /// Altura fixa; 0 = a do conteúdo.
    pub height: f32,
    pub padding: Sides,
    pub radius: Corners,
    pub border_width: f32,
    pub background: Color,
    pub border: Color,
    pub foreground: Color,
    /// Cor do ícone e do texto quando não é o mudo (`None` = `foreground`).
    pub icon_color: Option<Color>,
    pub text_color: Option<Color>,
    pub font: Font,
    pub font_size: f32,
    pub icon_size: f32,
    pub spacing: f32,
    pub show_icon: bool,
    pub show_bar: bool,
    pub show_text: bool,
    /// Largura reservada à porcentagem, em pixels (ela não muda de tamanho ao mudar o número).
    pub text_width: f32,
    /// Texto da porcentagem; `{value}` é o número.
    pub text_format: String,
    pub shadow: Option<Shadow>,
}

#[derive(Debug, Clone)]
pub struct Bar {
    /// Espessura da barra (na horizontal, a altura; na vertical, a largura).
    pub height: f32,
    /// Cantos da trilha.
    pub radius: Corners,
    /// Cantos do preenchimento.
    pub fill_radius: f32,
    pub background: Color,
    pub fill: Color,
    /// Cor do preenchimento acima de 100% (volume amplificado).
    pub over: Color,
    pub border_width: f32,
    pub border: Option<Color>,
    /// 0 = barra contínua; N = N blocos separados por `segment_spacing`.
    pub segments: usize,
    pub segment_spacing: f32,
}

#[derive(Debug, Clone)]
pub struct Volume {
    pub show: bool,
    /// Cor do ícone, da barra e do texto quando o som está mudo.
    pub muted: Color,
    /// Texto no lugar da porcentagem quando o som está mudo.
    pub muted_text: String,
}

#[derive(Debug, Clone)]
pub struct Brightness {
    pub show: bool,
    pub step: i32,
    pub outputs: Outputs,
}

impl Settings {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let g = "general";
        let monitor = r.string(g, "monitor").filter(|m| m != "focused");
        let w = "window";
        let font = iced_ext::font(conf.get(w, "font"));
        let window = Window {
            orientation: r.choice(
                w,
                "orientation",
                &[("horizontal", Orientation::Horizontal), ("vertical", Orientation::Vertical)],
                Orientation::Horizontal,
            ),
            width: r.length(w, "width", 340.0).max(120.0),
            height: r.length(w, "height", 0.0).max(0.0),
            padding: r.sides(w, "padding", all(14.0)),
            radius: r.corners(w, "radius", all_corners(14.0)),
            border_width: r.length(w, "border-width", 1.0),
            background: r.color_opt(w, "background").map_or(Color::TRANSPARENT, Into::into),
            border: r.color_opt(w, "border").map_or(Color::TRANSPARENT, Into::into),
            foreground: r.color(w, "foreground", rime_core::Color::WHITE).into(),
            icon_color: r.color_opt(w, "icon-color").map(Into::into),
            text_color: r.color_opt(w, "text-color").map(Into::into),
            font: Font { weight: iced_ext::weight(r.font_weight(w, "font-weight", 600)), ..font },
            font_size: r.length(w, "font-size", 15.0).max(6.0),
            icon_size: r.length(w, "icon-size", 26.0).max(8.0),
            spacing: r.length(w, "spacing", 12.0),
            show_icon: r.boolean(w, "show-icon", true),
            show_bar: r.boolean(w, "show-bar", true),
            show_text: r.boolean(w, "show-text", true),
            text_width: r.length(w, "text-width", 48.0).max(0.0),
            text_format: conf.get(w, "text-format").unwrap_or("{value}%").to_string(),
            shadow: r.shadow(w),
        };
        let b = "bar";
        let bar = Bar {
            height: r.length(b, "height", 10.0).max(2.0),
            radius: r.corners(b, "radius", all_corners(5.0)),
            fill_radius: r.length(b, "fill-radius", 5.0),
            background: r.color_opt(b, "background").map_or(Color::TRANSPARENT, Into::into),
            fill: r.color(b, "foreground", rime_core::Color::WHITE).into(),
            over: r.color(b, "over-foreground", rime_core::Color::WHITE).into(),
            border_width: r.length(b, "border-width", 0.0),
            border: r.color_opt(b, "border").map(Into::into),
            segments: r.integer(b, "segments", 0..=100, 0) as usize,
            segment_spacing: r.length(b, "segment-spacing", 2.0),
        };
        let v = "volume";
        let volume = Volume {
            show: r.boolean(v, "show", true),
            muted: r.color(v, "muted-foreground", rime_core::Color::WHITE).into(),
            muted_text: conf.get(v, "muted-text").unwrap_or("mudo").to_string(),
        };
        let br = "brightness";
        let outputs = r.conf.parse_with(br, "outputs", r.diag, parse_outputs).unwrap_or(Outputs::All);
        let brightness = Brightness {
            show: r.boolean(br, "show", true),
            step: r.integer(br, "step", 1..=50, 5) as i32,
            outputs,
        };
        Self {
            timeout: r.duration(g, "timeout", Duration::from_millis(1500)),
            position: r.placement(g, "position", Placement::Bottom),
            margin: r.sides(g, "margin", all(96.0)),
            monitor,
            window,
            bar,
            volume,
            brightness,
        }
    }
}

/// Lados com o mesmo valor.
pub fn all(v: f32) -> Sides {
    Sides { top: v, right: v, bottom: v, left: v }
}

pub fn all_corners(v: f32) -> Corners {
    Corners { top_left: v, top_right: v, bottom_right: v, bottom_left: v }
}

/// `all`, `none` ou uma lista de saídas separadas por vírgula (`DP-1, DP-2`).
pub fn parse_outputs(v: &str) -> Result<Outputs, String> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("all") {
        return Ok(Outputs::All);
    }
    if v.eq_ignore_ascii_case("none") {
        return Ok(Outputs::None);
    }
    let list: Vec<String> = v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    if list.is_empty() {
        return Err("use all, none ou uma lista de saídas (DP-1, DP-2)".into());
    }
    Ok(Outputs::List(list))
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
    fn outputs_accept_all_none_or_a_list() {
        assert_eq!(parse_outputs("all"), Ok(Outputs::All));
        assert_eq!(parse_outputs(" None "), Ok(Outputs::None));
        assert_eq!(parse_outputs("DP-1, DP-2"), Ok(Outputs::List(vec!["DP-1".into(), "DP-2".into()])));
        assert_eq!(parse_outputs("DP-1,"), Ok(Outputs::List(vec!["DP-1".into()])));
        assert!(parse_outputs(" , ").is_err());
    }

    #[test]
    fn padrao_sem_avisos_e_com_os_valores_de_antes() {
        let (s, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.position, Placement::Bottom);
        assert_eq!(s.margin.bottom, 96.0);
        assert_eq!(s.window.text_width, 48.0);
        assert_eq!(s.window.text_format, "{value}%");
        assert_eq!(s.window.orientation, Orientation::Horizontal);
        assert_eq!(s.bar.segments, 0);
        assert!(s.window.shadow.is_none());
        assert!(s.window.icon_color.is_none());
    }

    fn edges_of(s: &Settings) -> Edges {
        edges(s.position)
    }

    #[test]
    fn nove_posicoes_e_bordas_presas() {
        let cases = [
            ("top-left", Edges { top: true, left: true, ..Default::default() }),
            ("top", Edges { top: true, ..Default::default() }),
            ("top-right", Edges { top: true, right: true, ..Default::default() }),
            ("left", Edges { left: true, ..Default::default() }),
            ("center", Edges::default()),
            ("right", Edges { right: true, ..Default::default() }),
            ("bottom-left", Edges { bottom: true, left: true, ..Default::default() }),
            ("bottom", Edges { bottom: true, ..Default::default() }),
            ("bottom-right", Edges { bottom: true, right: true, ..Default::default() }),
        ];
        for (name, edges) in cases {
            let (s, d) = build(&format!("[general]\nposition = {name}\n"));
            assert!(d.is_empty(), "{name}: {:?}", d.messages());
            assert_eq!(edges_of(&s), edges, "{name}");
        }
    }

    #[test]
    fn margem_com_dois_valores_e_sombra_tira_a_folga() {
        let (s, d) = build("[general]\nmargin = 40 20\n[window]\nshadow = background\nshadow-blur = 10\nshadow-offset = 0 0\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        let e = s.window.shadow.expect("sombra").extent();
        let m = surface_margins(edges(Placement::BottomRight), s.margin, e);
        // Base 40 (vertical), 20 (horizontal); a folga de 10 em cada lado sai da margem.
        assert_eq!(m, [0, 10, 30, 0]);
        let m = surface_margins(edges(Placement::Center), s.margin, e);
        assert_eq!(m, [0, 0, 0, 0]);
    }

    #[test]
    fn barra_segmentada_e_textos() {
        let (s, d) = build("[bar]\nsegments = 10\nsegment-spacing = 3\n[window]\norientation = vertical\ntext-format = \"{value} %\"\n[volume]\nmuted-text = \"sem som\"\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.bar.segments, 10);
        assert_eq!(s.bar.segment_spacing, 3.0);
        assert_eq!(s.window.orientation, Orientation::Vertical);
        assert_eq!(s.window.text_format, "{value} %");
        assert_eq!(s.volume.muted_text, "sem som");
    }

    #[test]
    fn valor_invalido_avisa() {
        let (_, d) = build("[window]\norientation = diagonal\n[bar]\nsegments = muitos\n");
        assert_eq!(d.messages().len(), 2, "{:?}", d.messages());
    }

    #[test]
    fn fundo_vazio_e_transparente() {
        let (s, d) = build("[window]\nbackground = \"\"\nborder = \"\"\n[bar]\nbackground = \"\"\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.window.background.a, 0.0);
        assert_eq!(s.window.border.a, 0.0);
        assert_eq!(s.bar.background.a, 0.0);
        let (s, _) = build("");
        assert_eq!(s.window.background.a, 1.0, "o padrão continua opaco");
    }
}
