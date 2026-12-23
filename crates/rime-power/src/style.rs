//! Aparência do rime-power, montada a partir do `.conf` e da paleta compartilhada.

use std::path::PathBuf;

use iced::font::Weight;
use iced::Color;
use rime_core::iced_ext::weight;
use rime_core::reader::Reader;
use rime_core::value::{Corners, Placement, Shadow, Sides};
use rime_core::{paths, Conf, Diagnostics, Palette};

use crate::menu::Layout;

/// Texto de uma linha (rodapé).
#[derive(Debug, Clone)]
pub struct FooterStyle {
    pub show: bool,
    /// Dica de teclas (com o menu normal).
    pub hint: String,
    /// Aviso na confirmação (cor `alert`).
    pub confirm_hint: String,
    pub size: f32,
    pub color: Color,
    pub alert: Color,
    /// Distância da base da tela até o rodapé.
    pub distance: f32,
    pub font_family: Option<String>,
    pub font_weight: Weight,
}

/// Cores de um botão em um estado.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub background: Color,
    pub foreground: Color,
    pub border: Color,
    /// Cor do ícone; `None` = a cor do texto (`foreground`).
    pub icon: Option<Color>,
}

/// Onde o rótulo fica em relação ao ícone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelPosition {
    Below,
    Right,
    Above,
}

#[derive(Debug, Clone)]
pub struct ButtonStyle {
    pub width: f32,
    pub height: f32,
    pub radius: Corners,
    pub border_width: f32,
    /// Espaço entre o ícone e o rótulo.
    pub spacing: f32,
    pub icon_size: f32,
    pub font_size: f32,
    pub font_weight: Weight,
    pub show_icon: bool,
    pub show_label: bool,
    /// Mostra a letra de atalho dentro do cartão, no centro da base.
    pub show_key: bool,
    pub key_font_size: f32,
    pub key_color: Color,
    /// Distância da base do cartão até a letra de atalho.
    pub key_margin: f32,
    pub label_position: LabelPosition,
    pub shadow: Option<Shadow>,
    pub normal: Look,
    pub selected: Look,
    pub confirm: Look,
    /// Cor do preenchimento que avança no botão enquanto ele é segurado (com alfa).
    pub hold_color: Color,
    /// Cor do texto e do ícone enquanto o botão é segurado (sobre o preenchimento).
    pub hold_foreground: Color,
}

/// Título opcional, em cima dos botões.
#[derive(Debug, Clone)]
pub struct TitleStyle {
    pub text: String,
    pub size: f32,
    pub weight: Weight,
    pub color: Color,
    /// Espaço entre o título e os botões.
    pub spacing: f32,
}

/// Painel opcional atrás dos botões (e do título).
#[derive(Debug, Clone)]
pub struct PanelStyle {
    pub background: Color,
    pub border: Color,
    pub border_width: f32,
    pub radius: Corners,
    pub padding: Sides,
    pub shadow: Option<Shadow>,
}

/// Fundo da tela inteira: a imagem do monitor (desfocada), escurecida pela cor de `color`.
#[derive(Debug, Clone)]
pub struct Background {
    /// Cor do escurecimento sobre a imagem, ou sobre a área de trabalho se não houver imagem.
    /// Já inclui a opacidade (`dim`).
    pub scrim: Color,
    /// Desfoque da imagem, em pixels da tela (0 desliga).
    pub blur: f32,
    /// Usa a imagem que o rime-bg está mostrando no monitor do menu.
    pub rime_bg: bool,
    /// Imagem de `[background] image`, já conferida (existe).
    pub image: Option<PathBuf>,
}

impl Background {
    /// Imagem de fundo para o monitor `output` (o do menu). Com `rime-bg`, a imagem que o
    /// rime-bg mostra nesse monitor; sem `output`, a do primeiro monitor. Sem ela (ou com
    /// `rime-bg` desligado), `image`.
    /// `current` é o que o rime-bg grava (`rime_core::wallpaper::read_current`).
    pub fn image_for(&self, output: Option<&str>, current: &[(String, PathBuf)]) -> Option<PathBuf> {
        if self.rime_bg {
            let found = match output {
                Some(name) => current.iter().find(|(n, _)| n == name).map(|(_, p)| p.clone()),
                None => current.first().map(|(_, p)| p.clone()),
            };
            if let Some(path) = found.filter(|p| p.is_file()) {
                return Some(path);
            }
        }
        self.image.clone()
    }
}

#[derive(Debug, Clone)]
pub struct Style {
    pub font_family: Option<String>,
    pub background: Background,
    /// Como os botões se dispõem: linha, coluna ou grade.
    pub layout: Layout,
    /// Onde o conjunto de botões fica (uma das nove posições), acima do rodapé.
    pub position: Placement,
    /// Distância do conjunto à borda: vertical e horizontal.
    pub margin: [f32; 2],
    /// Espaço entre os botões (e entre as linhas, na coluna e na grade).
    pub row_spacing: f32,
    pub title: TitleStyle,
    pub panel: PanelStyle,
    pub button: ButtonStyle,
    pub footer: FooterStyle,
}

/// Leitor com cores: vazio = não definida (`None`), sem aviso.
fn color_opt(r: &mut Reader, section: &str, key: &str) -> Option<Color> {
    r.color_opt(section, key).map(Into::into)
}

fn color(r: &mut Reader, section: &str, key: &str, fallback: Color) -> Color {
    color_opt(r, section, key).unwrap_or(fallback)
}

fn text_or(r: &mut Reader, section: &str, key: &str, fallback: &str) -> String {
    r.conf.get(section, key).map_or_else(|| fallback.to_string(), |v| v.trim().to_string())
}

fn sides(r: &mut Reader, section: &str, key: &str, fallback: f32) -> Sides {
    r.sides(section, key, Sides { top: fallback, right: fallback, bottom: fallback, left: fallback })
}

/// Lista de ícones e rótulo, na ordem: `below`, `right` ou `above`.
fn label_position(v: &str) -> Result<LabelPosition, String> {
    match v.trim().to_ascii_lowercase().as_str() {
        "below" => Ok(LabelPosition::Below),
        "right" => Ok(LabelPosition::Right),
        "above" => Ok(LabelPosition::Above),
        _ => Err("use below, right ou above".into()),
    }
}

impl Style {
    pub fn from_conf(conf: &Conf, palette: &Palette, diag: &mut Diagnostics) -> Self {
        let mut r = Reader::new(conf, palette, diag);
        let fg = Color::WHITE;
        let font_family = r.string("window", "font");

        // `dim` vale para a cor do escurecimento; a cor é uma entrada da paleta (sem alfa próprio).
        let background = {
            let color = color(&mut r, "background", "color", Color::BLACK);
            let dim = r.number("background", "dim", 0.0..=1.0, 0.6);
            let blur = r.number("background", "blur", 0.0..=200.0, 20.0);
            let rime_bg = r.boolean("background", "rime-bg", true);
            let image = r.string("background", "image").and_then(|p| {
                let path = paths::expand_home(&p);
                if path.is_file() {
                    Some(path)
                } else {
                    let origin = r.conf.entry("background", "image").map(|e| e.origin.to_string()).unwrap_or_default();
                    r.diag.warn(format!("{origin}: [background] image = {p}: arquivo não encontrado; usando só a cor"));
                    None
                }
            });
            Background { scrim: Color { a: color.a * dim, ..color }, blur, rime_bg, image }
        };

        let layout = {
            let columns = r.integer("layout", "columns", 1..=8, 2).max(1) as usize;
            let kind = r.choice(
                "layout",
                "orientation",
                &[("row", Layout::Row), ("column", Layout::Column), ("grid", Layout::Grid { columns })],
                Layout::Row,
            );
            match kind {
                Layout::Grid { .. } => Layout::Grid { columns },
                other => other,
            }
        };
        let position = r.placement("layout", "position", Placement::Center);
        let margin = r.padding("layout", "margin", [0.0, 0.0]);

        let look = |r: &mut Reader, prefix: &str, fallback: Look| Look {
            background: color(r, "button", &format!("{prefix}-background"), fallback.background),
            foreground: color(r, "button", &format!("{prefix}-foreground"), fallback.foreground),
            border: color(r, "button", &format!("{prefix}-border"), fallback.border),
            icon: color_opt(r, "button", &format!("{prefix}-icon-color")),
        };
        let normal = look(&mut r, "normal", Look { background: Color::BLACK, foreground: fg, border: fg, icon: None });
        let selected = look(&mut r, "selected", normal);
        let confirm = look(&mut r, "confirm", normal);
        let hold_color = color(&mut r, "button", "hold-color", Color { a: 0.35, ..selected.border });
        let hold_foreground = color(&mut r, "button", "hold-foreground", selected.foreground);
        let button = ButtonStyle {
            width: r.length("button", "width", 180.0),
            height: r.length("button", "height", 180.0),
            radius: r.corners("button", "radius", Corners { top_left: 16.0, top_right: 16.0, bottom_right: 16.0, bottom_left: 16.0 }),
            border_width: r.length("button", "border-width", 2.0),
            spacing: r.length("button", "spacing", 14.0),
            icon_size: r.length("button", "icon-size", 64.0),
            font_size: r.length("button", "font-size", 16.0),
            font_weight: weight(r.font_weight("button", "font-weight", 600)),
            show_icon: r.boolean("button", "show-icon", true),
            show_label: r.boolean("button", "show-label", true),
            show_key: r.boolean("button", "show-key", true),
            key_font_size: r.length("button", "key-font-size", 13.0),
            key_color: color(&mut r, "button", "key-color", Color { a: 0.4, ..normal.foreground }),
            key_margin: r.length("button", "key-margin", 10.0),
            label_position: r.conf.parse_with("button", "label-position", r.diag, label_position).unwrap_or(LabelPosition::Below),
            shadow: r.shadow("button"),
            normal,
            selected,
            confirm,
            hold_color,
            hold_foreground,
        };

        let title_color = color(&mut r, "title", "color", fg);
        let title = TitleStyle {
            text: r.string("title", "text").unwrap_or_default(),
            size: r.length("title", "font-size", 28.0).max(6.0),
            weight: weight(r.font_weight("title", "font-weight", 600)),
            color: title_color,
            spacing: r.length("title", "spacing", 24.0),
        };

        let panel = PanelStyle {
            background: color(&mut r, "panel", "background", Color::TRANSPARENT),
            border: color(&mut r, "panel", "border", fg),
            border_width: r.length("panel", "border-width", 0.0),
            radius: r.corners("panel", "radius", Corners::default()),
            padding: sides(&mut r, "panel", "padding", 0.0),
            shadow: r.shadow("panel"),
        };

        let footer_muted = color(&mut r, "footer", "muted", fg);
        Self {
            font_family,
            background,
            layout,
            position,
            margin,
            row_spacing: r.length("row", "spacing", 24.0),
            title,
            panel,
            button,
            footer: FooterStyle {
                show: r.boolean("footer", "show", true),
                hint: text_or(&mut r, "footer", "hint", "←→/Ctrl+hl ou Tab escolhe · Segure Enter para ativar · Esc fecha"),
                confirm_hint: text_or(&mut r, "footer", "confirm-hint", "Pressione de novo para confirmar"),
                size: r.length("footer", "font-size", 13.0),
                color: footer_muted,
                alert: color(&mut r, "footer", "alert", fg),
                distance: r.length("footer", "distance", 64.0),
                font_family: r.string("footer", "font"),
                font_weight: weight(r.font_weight("footer", "font-weight", 400)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rime_core::colors::DEFAULT_COLORS;

    fn build(user: &str) -> (Style, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let cconf = Conf::parse(DEFAULT_COLORS, "colors", &mut d);
        let palette = Palette::from_conf(&cconf, &mut d);
        let mut conf = Conf::parse(crate::DEFAULT_CONF, "padrão", &mut d);
        let user = Conf::parse(user, "user", &mut d);
        user.warn_unknown_against(&conf, &mut d);
        conf.merge(user);
        (Style::from_conf(&conf, &palette, &mut d), d)
    }

    #[test]
    fn padrao_do_conf_embutido() {
        let (s, d) = build("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.background.blur, 20.0);
        assert!(s.background.rime_bg);
        assert!(s.background.image.is_none());
        // Sem imagem, a cor de escurecimento é a antiga camada (fundo com opacidade 0.6).
        assert!((s.background.scrim.a - 0.6).abs() < 1e-6, "{}", s.background.scrim.a);
        assert_eq!(s.layout, Layout::Row);
        assert_eq!(s.position, Placement::Center);
        assert_eq!(s.margin, [0.0, 0.0]);
        assert_eq!(s.footer.distance, 64.0);
        assert_eq!(s.row_spacing, 24.0);
        assert!(s.title.text.is_empty());
        assert_eq!(s.panel.background, Color::TRANSPARENT);
        assert_eq!(s.panel.border_width, 0.0);
        assert!(s.panel.shadow.is_none());
        assert!(s.button.shadow.is_none());
        assert_eq!(s.button.radius.top_left, 16.0);
        assert_eq!(s.button.label_position, LabelPosition::Below);
        assert!(s.button.show_icon && s.button.show_label);
        assert!(s.button.show_key);
        assert_eq!(s.button.key_font_size, 13.0);
        assert_eq!(s.button.key_margin, 10.0);
        assert!((s.button.key_color.a - 0.4).abs() < 1e-6, "{}", s.button.key_color.a);
        assert_eq!(s.button.normal.icon, None);
        assert_eq!(s.footer.hint, "←→/Ctrl+hl ou Tab escolhe · Segure Enter para ativar · Esc fecha");
        assert!((s.button.hold_color.a - 0.35).abs() < 1e-6, "{}", s.button.hold_color.a);
    }

    #[test]
    fn valores_invalidos_avisam() {
        let (s, d) = build("[background]\ndim = 3\nblur = -1\nimage = /nao/existe.png\n");
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
        assert_eq!(s.background.blur, 20.0);
        assert!(s.background.image.is_none());
    }

    #[test]
    fn imagem_do_monitor_do_menu() {
        let (s, _) = build("");
        let current = vec![
            ("DP-1".to_string(), PathBuf::from("/nao/existe/um.png")),
            ("DP-2".to_string(), PathBuf::from("/nao/existe/dois.png")),
        ];
        // Sem arquivo no disco, nenhuma imagem do rime-bg é usada.
        assert_eq!(s.background.image_for(Some("DP-2"), &current), None);
        let (mut s, _) = build("");
        s.background.image = Some(PathBuf::from("/caminho/da/config.png"));
        assert_eq!(s.background.image_for(Some("DP-2"), &current), Some(PathBuf::from("/caminho/da/config.png")));
        s.background.rime_bg = false;
        assert_eq!(s.background.image_for(None, &current), Some(PathBuf::from("/caminho/da/config.png")));
    }

    #[test]
    fn opcoes_novas() {
        let (s, d) = build(
            "[layout]\norientation = grid\ncolumns = 3\nposition = bottom-right\nmargin = 10 20\n\
             [title]\ntext = Energia\n[panel]\nbackground = surface\nborder-width = 2\npadding = 8\nshadow = background\n\
             [button]\nradius = 4 8 12 16\nshow-label = false\nlabel-position = above\nnormal-icon-color = accent\n\
             [footer]\ndistance = 30\nshow = false\nhint = Setas\n",
        );
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(s.layout, Layout::Grid { columns: 3 });
        assert_eq!(s.position, Placement::BottomRight);
        assert_eq!(s.margin, [10.0, 20.0]);
        assert_eq!(s.title.text, "Energia");
        assert_eq!(s.panel.border_width, 2.0);
        assert_eq!(s.panel.padding.top, 8.0);
        assert!(s.panel.shadow.is_some());
        assert_eq!(s.button.radius.bottom_left, 16.0);
        assert!(!s.button.show_label);
        assert_eq!(s.button.label_position, LabelPosition::Above);
        assert!(s.button.normal.icon.is_some());
        assert!(s.button.selected.icon.is_none());
        assert_eq!(s.footer.distance, 30.0);
        assert!(!s.footer.show);
        assert_eq!(s.footer.hint, "Setas");
    }

    #[test]
    fn letra_de_atalho_com_valores_proprios() {
        let (s, d) = build("[button]\nshow-key = false\nkey-font-size = 20\nkey-margin = 4\nkey-color = accent\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert!(!s.button.show_key);
        assert_eq!(s.button.key_font_size, 20.0);
        assert_eq!(s.button.key_margin, 4.0);
        assert_eq!(s.button.key_color.a, 1.0);
    }

    #[test]
    fn coluna_ignora_colunas() {
        let (s, _) = build("[layout]\norientation = column\ncolumns = 5\n");
        assert_eq!(s.layout, Layout::Column);
    }

    #[test]
    fn posicao_invalida_avisa() {
        let (s, d) = build("[layout]\nposition = meio\nmargin = 1 2 3\n[button]\nlabel-position = left\n");
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
        assert_eq!(s.position, Placement::Center);
        assert_eq!(s.button.label_position, LabelPosition::Below);
    }
}
