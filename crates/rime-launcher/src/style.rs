//! Aparência do rime-launcher, montada a partir do `.conf` e da paleta compartilhada.

use std::time::Duration;

use iced::alignment::Horizontal;
use iced::font::Weight;
use iced::Color;
use rime_core::iced_ext::weight;
use rime_core::reader::Reader;
use rime_core::value::{self, Corners, Placement, Shadow, Sides};
use rime_core::{Conf, Diagnostics, Palette};

/// Altura de linha padrão do texto no iced (1,3 × tamanho da fonte).
const LINE_HEIGHT: f32 = 1.3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub color: Color,
    pub width: f32,
}

/// Largura do painel: pixels, ou porcentagem da largura da tela (1 a 100).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    Px(f32),
    Percent(u16),
}

#[derive(Debug, Clone)]
pub struct WindowStyle {
    pub background: Color,
    pub border: Border,
    pub radius: Corners,
    pub padding: Sides,
    pub spacing: f32,
    pub width: Width,
    /// Onde o painel fica na tela (uma das nove posições).
    pub position: Placement,
    /// Distância da borda da tela: vertical e horizontal.
    pub margin: [f32; 2],
    pub shadow: Option<Shadow>,
    pub font_family: Option<String>,
}

/// Ícone do campo de busca (lupa).
#[derive(Debug, Clone)]
pub struct InputIcon {
    pub name: String,
    pub size: f32,
    pub spacing: f32,
}

#[derive(Debug, Clone)]
pub struct InputStyle {
    pub background: Color,
    pub color: Color,
    pub placeholder: Color,
    pub selection: Color,
    pub border: Border,
    pub focus_border: Option<Color>,
    pub radius: Corners,
    pub padding: Sides,
    pub font_size: f32,
    pub font_family: Option<String>,
    pub font_weight: Weight,
    pub placeholder_text: String,
    pub dmenu_placeholder_text: String,
    /// Campo abaixo da lista (em vez de em cima).
    pub bottom: bool,
    pub icon: Option<InputIcon>,
}

#[derive(Debug, Clone, Copy)]
pub struct ListStyle {
    /// Espaço entre linhas (e entre células, na grade).
    pub spacing: f32,
    /// Colunas: 1 é a lista; mais de 1 é a grade.
    pub columns: usize,
    /// Altura de cada célula da grade.
    pub cell_height: f32,
}

/// Estado de linha: só o que estiver definido na seção (o resto herda de `[row]`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RowState {
    pub background: Option<Color>,
    pub color: Option<Color>,
    pub border: Option<Border>,
    pub radius: Option<Corners>,
}

#[derive(Debug, Clone, Copy)]
pub struct RowStyle {
    pub normal: RowState,
    pub hover: RowState,
    pub selected: RowState,
    pub radius: Corners,
    pub height: f32,
    pub dmenu_height: f32,
    pub padding: Sides,
    /// Faixa ao lado da linha selecionada (0 = sem faixa).
    pub accent_width: f32,
    pub accent_color: Color,
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    pub color: Option<Color>,
    pub selected_color: Option<Color>,
    pub font_size: f32,
    pub weight: Weight,
    pub align: Horizontal,
}

#[derive(Debug, Clone, Copy)]
pub struct SubtitleStyle {
    pub text: TextStyle,
    pub show: bool,
    /// Ao lado do nome (`true`) ou embaixo (`false`).
    pub right: bool,
    /// Espaço entre o nome e o subtítulo, quando ele está ao lado.
    pub spacing: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct IconStyle {
    pub show: bool,
    pub size: f32,
    /// À direita do texto (`true`) ou à esquerda.
    pub right: bool,
    /// Espaço entre o ícone e o texto (na grade, entre o ícone e o nome).
    pub spacing: f32,
}

#[derive(Debug, Clone)]
pub struct EmptyStyle {
    pub text: String,
    pub font_size: f32,
    pub color: Color,
    pub padding: Sides,
}

#[derive(Debug, Clone)]
pub struct FooterStyle {
    pub show: bool,
    pub hint: String,
    pub dmenu_hint: String,
    /// Contador "posição/total".
    pub counter: bool,
    pub font_size: f32,
    pub color: Color,
    pub font_family: Option<String>,
    pub font_weight: Weight,
}

#[derive(Debug, Clone)]
pub struct Style {
    pub window: WindowStyle,
    pub input: InputStyle,
    pub list: ListStyle,
    pub row: RowStyle,
    pub title: TextStyle,
    pub subtitle: SubtitleStyle,
    pub icon: IconStyle,
    pub empty: EmptyStyle,
    pub footer: FooterStyle,
    pub backdrop: Backdrop,
}

/// Escurecimento da tela atrás do painel.
#[derive(Debug, Clone, Copy)]
pub struct Backdrop {
    /// Cor já com a opacidade aplicada.
    pub color: Color,
    pub fade: Duration,
}

/// Cor opcional: vazio = não definida (sem aviso).
fn color_opt(r: &mut Reader, section: &str, key: &str) -> Option<Color> {
    r.color_opt(section, key).map(Into::into)
}

fn color(r: &mut Reader, section: &str, key: &str, fallback: Color) -> Color {
    color_opt(r, section, key).unwrap_or(fallback)
}

/// Cantos opcionais: vazio = não definido, herda de quem chama.
fn corners_opt(r: &mut Reader, section: &str, key: &str) -> Option<Corners> {
    if r.conf.get(section, key).is_some_and(|v| v.trim().is_empty()) {
        return None;
    }
    Some(r.corners(section, key, Corners::default()))
}

fn text_or(r: &mut Reader, section: &str, key: &str, fallback: &str) -> String {
    r.conf.get(section, key).map_or_else(|| fallback.to_string(), |v| v.trim().to_string())
}

fn row_state(r: &mut Reader, section: &str) -> RowState {
    let color = color_opt(r, section, "border");
    let width = r.length_opt(section, "border-width");
    let border = match (color, width) {
        (None, None) => None,
        (c, w) => Some(Border { color: c.unwrap_or(Color::TRANSPARENT), width: w.unwrap_or(1.0) }),
    };
    RowState {
        background: color_opt(r, section, "background"),
        color: color_opt(r, section, "foreground"),
        border,
        radius: corners_opt(r, section, "radius"),
    }
}

fn text_style(r: &mut Reader, section: &str, sel: &str, size: f32, weight_default: u16) -> TextStyle {
    let align = r.choice(section, "align", ALIGN, Horizontal::Left);
    TextStyle {
        color: color_opt(r, section, "color"),
        selected_color: color_opt(r, sel, "color"),
        font_size: r.length(section, "font-size", size).max(6.0),
        weight: weight(r.font_weight(section, "font-weight", weight_default)),
        align,
    }
}

const ALIGN: &[(&str, Horizontal)] = &[("left", Horizontal::Left), ("center", Horizontal::Center), ("right", Horizontal::Right)];

/// Largura: `640` ou `640px` (pixels, mínimo 200) ou `70%` (da largura da tela).
pub fn width(v: &str) -> Result<Width, String> {
    let v = v.trim();
    match v.strip_suffix('%') {
        Some(p) => {
            let n: u16 = p.trim().parse().map_err(|_| "porcentagem inválida (use de 1% a 100%)".to_string())?;
            if (1..=100).contains(&n) { Ok(Width::Percent(n)) } else { Err("use de 1% a 100%".into()) }
        }
        None => Ok(Width::Px(value::length(v)?.max(200.0))),
    }
}

impl Style {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let fg = Color::WHITE;

        let window = WindowStyle {
            background: color(&mut r, "window", "background", Color::BLACK),
            border: Border {
                color: color(&mut r, "window", "border", fg),
                width: r.length("window", "border-width", 0.0),
            },
            radius: r.corners("window", "radius", Corners::default()),
            padding: r.sides("window", "padding", Sides { top: 12.0, right: 12.0, bottom: 12.0, left: 12.0 }),
            spacing: r.length("window", "spacing", 8.0),
            width: r.conf.parse_with("window", "width", r.diag, width).unwrap_or(Width::Px(640.0)),
            position: r.placement("window", "position", Placement::Center),
            margin: r.padding("window", "margin", [0.0, 0.0]),
            shadow: r.shadow("window"),
            font_family: r.string("window", "font"),
        };

        let icon_name = text_or(&mut r, "input", "icon", "system-search-symbolic");
        let input = InputStyle {
            background: color(&mut r, "input", "background", Color::BLACK),
            color: color(&mut r, "input", "foreground", fg),
            placeholder: color(&mut r, "input", "placeholder", fg),
            selection: color(&mut r, "input", "selection", fg),
            border: Border {
                color: color(&mut r, "input", "border", fg),
                width: r.length("input", "border-width", 1.0),
            },
            focus_border: color_opt(&mut r, "input", "border-focus"),
            radius: r.corners("input", "radius", Corners::default()),
            padding: r.sides("input", "padding", Sides { top: 10.0, right: 12.0, bottom: 10.0, left: 12.0 }),
            font_size: r.length("input", "font-size", 18.0).max(6.0),
            font_family: r.string("input", "font"),
            font_weight: weight(r.font_weight("input", "font-weight", 400)),
            placeholder_text: text_or(&mut r, "input", "placeholder-text", "Abrir aplicativo…"),
            dmenu_placeholder_text: text_or(&mut r, "input", "dmenu-placeholder-text", "Buscar…"),
            bottom: r.choice("input", "position", &[("top", false), ("bottom", true)], false),
            icon: r.boolean("input", "show-icon", false).then(|| InputIcon {
                name: icon_name,
                size: r.length("input", "icon-size", 16.0).max(4.0),
                spacing: r.length("input", "icon-spacing", 8.0),
            }),
        };

        let normal = row_state(&mut r, "row");
        let accent_width = r.length("row.selected", "accent-width", 0.0);
        let row = RowStyle {
            normal: RowState { color: normal.color.or(Some(fg)), ..normal },
            hover: row_state(&mut r, "row.hover"),
            selected: row_state(&mut r, "row.selected"),
            radius: r.corners("row", "radius", Corners::default()),
            height: r.length("row", "height", 48.0).max(12.0),
            dmenu_height: r.length("row", "dmenu-height", 30.0).max(12.0),
            padding: r.sides("row", "padding", Sides { top: 0.0, right: 10.0, bottom: 0.0, left: 10.0 }),
            accent_width,
            accent_color: color(&mut r, "row.selected", "accent-color", fg),
        };

        let list = ListStyle {
            spacing: r.length("list", "spacing", 0.0),
            columns: r.integer("list", "columns", 1..=8, 1).max(1) as usize,
            cell_height: r.length("list", "cell-height", 96.0).max(12.0),
        };

        let icon = IconStyle {
            show: r.boolean("icon", "show", true),
            size: r.length("icon", "size", 32.0).max(8.0),
            right: r.choice("icon", "position", &[("left", false), ("right", true)], false),
            spacing: r.length("icon", "spacing", 12.0),
        };

        let subtitle = SubtitleStyle {
            text: text_style(&mut r, "subtitle", "subtitle.selected", 12.0, 400),
            show: r.boolean("subtitle", "show", true),
            right: r.choice("subtitle", "position", &[("below", false), ("right", true)], false),
            spacing: r.length("subtitle", "spacing", 8.0),
        };

        let footer_color = color(&mut r, "footer", "color", fg);
        Self {
            window,
            input,
            list,
            row,
            title: text_style(&mut r, "title", "title.selected", 16.0, 600),
            subtitle,
            icon,
            empty: EmptyStyle {
                text: text_or(&mut r, "empty", "text", "Nenhum resultado"),
                font_size: r.length("empty", "font-size", 14.0).max(6.0),
                color: color(&mut r, "empty", "color", footer_color),
                padding: r.sides("empty", "padding", Sides { top: 12.0, right: 12.0, bottom: 12.0, left: 12.0 }),
            },
            footer: FooterStyle {
                show: r.boolean("footer", "show", true),
                hint: text_or(&mut r, "footer", "hint", "Enter abre · ↑↓ navega · Esc fecha"),
                dmenu_hint: text_or(&mut r, "footer", "dmenu-hint", "Enter escolhe · Shift+Enter usa o texto · Esc cancela"),
                counter: r.boolean("footer", "show-counter", true),
                font_size: r.length("footer", "font-size", 12.0).max(6.0),
                color: footer_color,
                font_family: r.string("footer", "font"),
                font_weight: weight(r.font_weight("footer", "font-weight", 400)),
            },
            backdrop: Backdrop {
                color: {
                    let c = color(&mut r, "backdrop", "color", Color::BLACK);
                    let opacity = r.number("backdrop", "opacity", 0.0..=1.0, 0.5);
                    Color { a: c.a * opacity, ..c }
                },
                fade: r.duration("backdrop", "fade", Duration::from_millis(120)),
            },
        }
    }

    /// Altura de uma linha (ou célula, na grade).
    pub fn row_height(&self, dmenu: bool) -> f32 {
        if self.list.columns > 1 {
            self.list.cell_height
        } else if dmenu {
            self.row.dmenu_height
        } else {
            self.row.height
        }
    }

    /// Altura do campo de busca: a linha do texto ou o ícone, o que for maior, mais o padding e a borda.
    pub fn input_height(&self) -> f32 {
        let mut content = self.input.font_size * LINE_HEIGHT;
        if let Some(icon) = &self.input.icon {
            content = content.max(icon.size);
        }
        content + self.input.padding.vertical() + self.input.border.width * 2.0
    }

    pub fn footer_height(&self) -> f32 {
        self.footer.font_size * LINE_HEIGHT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str, colors: &str) -> (Style, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        cconf.merge(Conf::parse(colors, "user-colors", &mut d));
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let user = Conf::parse(user, "user", &mut d);
        user.warn_unknown_against(&conf, &mut d);
        conf.merge(user);
        (Style::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn default_conf_is_clean() {
        let (s, d) = build("", "");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.window.background, Color::from_rgb8(0x24, 0x28, 0x3b));
        assert_eq!(s.title.selected_color, Some(Color::from_rgb8(0x7a, 0xa2, 0xf7)));
        assert_eq!(s.title.weight, Weight::Semibold);
        assert_eq!(s.row.selected.border.unwrap().width, 1.0);
        assert!(s.row.hover.border.is_none());
        assert_eq!(s.input.padding.vertical(), 20.0);
        assert_eq!(s.input.padding.horizontal(), 24.0);
        assert_eq!(s.window.position, Placement::Center);
        assert_eq!(s.window.width, Width::Px(640.0));
        assert!(s.window.shadow.is_none());
        assert!(s.input.icon.is_none());
        assert_eq!(s.list.columns, 1);
        assert_eq!(s.row.accent_width, 0.0);
        assert_eq!(s.input.placeholder_text, "Abrir aplicativo…");
        assert!(s.footer.counter);
    }

    #[test]
    fn colors_follow_shared_palette() {
        // Mudar a paleta compartilhada muda o launcher sem tocar no rime-launcher.conf.
        let (s, d) = build("", "[colors]\naccent = #ff0000\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.title.selected_color, Some(Color::from_rgb8(255, 0, 0)));
        assert_eq!(s.input.focus_border, Some(Color::from_rgb8(255, 0, 0)));
    }

    #[test]
    fn literal_colors_and_typos_warn() {
        let (s, d) = build("[window]\nbackground = #000000\nwidht = 700\n[row.selected]\nbackground = accent-alt\n", "");
        assert_eq!(d.messages().len(), 2, "{:?}", d.messages());
        // O valor literal foi recusado: continua o padrão.
        assert_eq!(s.window.background, Color::from_rgb8(0x24, 0x28, 0x3b));
        assert_eq!(s.row.selected.background, Some(Color::from_rgb8(0xbb, 0x9a, 0xf7)));
    }

    #[test]
    fn posicao_e_largura() {
        assert_eq!(value::placement("bottom-left").unwrap(), Placement::BottomLeft);
        assert_eq!(value::placement(" Top ").unwrap(), Placement::Top);
        assert!(value::placement("meio").is_err());
        assert_eq!(width("70%").unwrap(), Width::Percent(70));
        assert!(width("0%").is_err());
        assert!(width("101%").is_err());
        assert_eq!(width("100px").unwrap(), Width::Px(200.0));
        assert_eq!(width("900").unwrap(), Width::Px(900.0));
    }

    #[test]
    fn novas_opcoes_lidas() {
        let (s, d) = build(
            "[window]\nposition = top-right\nmargin = 8 16\nwidth = 50%\nradius = 4 20 6 2\npadding = 1 2 3 4\n\
             shadow = background 50%\nshadow-blur = 9\n[input]\nposition = bottom\nshow-icon = true\nfont-weight = bold\n\
             [list]\ncolumns = 3\ncell-height = 80\n[row.selected]\naccent-width = 4\naccent-color = accent\n\
             [row.hover]\nradius = 2\n[icon]\nposition = right\n[subtitle]\nposition = right\nalign = center\n\
             [footer]\nshow = false\nshow-counter = false\n[empty]\ntext = Vazio\n",
            "",
        );
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.window.position, Placement::TopRight);
        assert_eq!(s.window.margin, [8.0, 16.0]);
        assert_eq!(s.window.width, Width::Percent(50));
        assert_eq!(s.window.radius.top_left, 4.0);
        assert_eq!(s.window.radius.top_right, 20.0);
        assert_eq!(s.window.padding.left, 4.0);
        assert_eq!(s.window.shadow.map(|sh| sh.blur), Some(9.0));
        assert!(s.input.bottom);
        assert_eq!(s.input.icon.as_ref().map(|i| i.name.as_str()), Some("system-search-symbolic"));
        assert_eq!(s.input.font_weight, Weight::Bold);
        assert_eq!(s.list.columns, 3);
        assert_eq!(s.list.cell_height, 80.0);
        assert_eq!(s.row.accent_width, 4.0);
        assert_eq!(s.row.hover.radius.map(|c| c.top_left), Some(2.0));
        assert!(s.row.selected.radius.is_none());
        assert!(s.icon.right);
        assert!(s.subtitle.right);
        assert_eq!(s.subtitle.text.align, Horizontal::Center);
        assert!(!s.footer.show);
        assert!(!s.footer.counter);
        assert_eq!(s.empty.text, "Vazio");
    }

    #[test]
    fn altura_do_campo_com_icone_e_do_rodape() {
        let (s, _) = build("", "");
        // 18 × 1,3 + 20 de padding + 2 de borda.
        assert!((s.input_height() - 45.4).abs() < 1e-4, "{}", s.input_height());
        let (s, _) = build("[input]\nshow-icon = true\nicon-size = 32\n", "");
        assert!((s.input_height() - 54.0).abs() < 1e-4, "{}", s.input_height());
        assert!((s.footer_height() - 15.6).abs() < 1e-4);
    }
}
