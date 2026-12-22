//! Leitura tipada do `.conf` de um programa, com a paleta compartilhada para as cores.
//!
//! Valor inválido: aviso em `Diagnostics` e o padrão embutido (ou o `fallback`) continua.

use std::time::Duration;

use crate::colors::{Color, Palette};
use crate::conf::{Conf, Diagnostics};
use crate::value::{self, Corners, Placement, Shadow, Sides};

/// Desfoque padrão de uma sombra quando `*-blur` falta (vocabulário comum).
pub const SHADOW_BLUR: f32 = 16.0;
/// Deslocamento padrão de uma sombra quando `*-offset` falta: `vertical horizontal`.
pub const SHADOW_OFFSET: [f32; 2] = [4.0, 0.0];

pub struct Reader<'a> {
    pub conf: &'a Conf,
    pub palette: &'a Palette,
    pub diag: &'a mut Diagnostics,
}

impl<'a> Reader<'a> {
    pub fn new(conf: &'a Conf, palette: &'a Palette, diag: &'a mut Diagnostics) -> Self {
        Self { conf, palette, diag }
    }

    /// Lê uma chave com `parse`, percorrendo as camadas de cima para baixo. Uma camada com valor
    /// vazio (`chave =`) significa "não definido": para ali, sem aviso, mesmo que a de cima tenha
    /// dado um aviso. Um valor inválido avisa e cai na camada de baixo.
    fn read_opt<T>(&mut self, section: &str, key: &str, parse: impl Fn(&str) -> Result<T, String>) -> Option<T> {
        let mut entry = self.conf.entry(section, key);
        while let Some(e) = entry {
            if e.value.trim().is_empty() {
                return None;
            }
            match parse(&e.value) {
                Ok(v) => return Some(v),
                Err(err) => {
                    self.diag.warn(format!("{}: [{section}] {key} = {}: {err}", e.origin, e.value));
                    entry = e.previous.as_deref();
                }
            }
        }
        None
    }

    /// Cor da paleta; valor vazio (`chave = ""`) conta como não definido, sem aviso.
    pub fn color_opt(&mut self, section: &str, key: &str) -> Option<Color> {
        let palette = self.palette;
        self.read_opt(section, key, |v| palette.resolve(v))
    }

    pub fn color(&mut self, section: &str, key: &str, fallback: Color) -> Color {
        self.color_opt(section, key).unwrap_or(fallback)
    }

    /// Comprimento; vazio em qualquer camada conta como não definido, sem aviso.
    pub fn length_opt(&mut self, section: &str, key: &str) -> Option<f32> {
        self.read_opt(section, key, value::length)
    }

    pub fn length(&mut self, section: &str, key: &str, fallback: f32) -> f32 {
        self.length_opt(section, key).unwrap_or(fallback)
    }

    pub fn padding(&mut self, section: &str, key: &str, fallback: [f32; 2]) -> [f32; 2] {
        self.conf.parse_with(section, key, self.diag, value::padding).unwrap_or(fallback)
    }

    /// Um, dois ou quatro lados (veja [`value::sides`]).
    pub fn sides(&mut self, section: &str, key: &str, fallback: Sides) -> Sides {
        self.conf.parse_with(section, key, self.diag, value::sides).unwrap_or(fallback)
    }

    /// Um, dois ou quatro cantos (veja [`value::corners`]).
    pub fn corners(&mut self, section: &str, key: &str, fallback: Corners) -> Corners {
        self.conf.parse_with(section, key, self.diag, value::corners).unwrap_or(fallback)
    }

    /// Sombra da seção, com as chaves `shadow` (cor da paleta), `shadow-blur` e `shadow-offset`.
    /// Sem `shadow`, ou com ele vazio, não há sombra: `None`. Sem as outras duas, valem
    /// [`SHADOW_BLUR`] e [`SHADOW_OFFSET`].
    pub fn shadow(&mut self, section: &str) -> Option<Shadow> {
        self.shadow_prefixed(section, "shadow")
    }

    /// Como [`Reader::shadow`], com as chaves `prefixo`, `prefixo-blur` e `prefixo-offset`
    /// (por exemplo `menu-shadow`), para uma seção com mais de uma sombra.
    pub fn shadow_prefixed(&mut self, section: &str, prefix: &str) -> Option<Shadow> {
        let color = self.color_opt(section, prefix)?;
        let blur = self.length(section, &format!("{prefix}-blur"), SHADOW_BLUR);
        let offset = self.read_opt(section, &format!("{prefix}-offset"), value::offset).unwrap_or(SHADOW_OFFSET);
        Some(Shadow { color, blur, offset })
    }

    /// Uma das nove posições (veja [`value::placement`]).
    pub fn placement(&mut self, section: &str, key: &str, fallback: Placement) -> Placement {
        self.conf.parse_with(section, key, self.diag, value::placement).unwrap_or(fallback)
    }

    pub fn boolean(&mut self, section: &str, key: &str, fallback: bool) -> bool {
        self.conf.parse_with(section, key, self.diag, value::boolean).unwrap_or(fallback)
    }

    pub fn duration(&mut self, section: &str, key: &str, fallback: Duration) -> Duration {
        self.conf.parse_with(section, key, self.diag, value::duration).unwrap_or(fallback)
    }

    /// Inteiro dentro de `range` (inclusivo).
    pub fn integer(&mut self, section: &str, key: &str, range: std::ops::RangeInclusive<i64>, fallback: i64) -> i64 {
        self.conf
            .parse_with(section, key, self.diag, |v| {
                let n = value::integer(v)?;
                if range.contains(&n) {
                    Ok(n)
                } else {
                    Err(format!("use de {} a {}", range.start(), range.end()))
                }
            })
            .unwrap_or(fallback)
    }

    /// Número decimal dentro de `range` (inclusivo).
    pub fn number(&mut self, section: &str, key: &str, range: std::ops::RangeInclusive<f32>, fallback: f32) -> f32 {
        self.conf
            .parse_with(section, key, self.diag, |v| {
                let n: f32 = v.trim().parse().map_err(|_| "número inválido".to_string())?;
                if range.contains(&n) {
                    Ok(n)
                } else {
                    Err(format!("use de {} a {}", range.start(), range.end()))
                }
            })
            .unwrap_or(fallback)
    }

    /// Peso de fonte de 100 a 900 (aceita também nomes: normal, semibold, bold…).
    pub fn font_weight(&mut self, section: &str, key: &str, fallback: u16) -> u16 {
        self.conf.parse_with(section, key, self.diag, value::font_weight).unwrap_or(fallback)
    }

    /// Texto livre; vazio vira `None`.
    pub fn string(&mut self, section: &str, key: &str) -> Option<String> {
        self.conf.get(section, key).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
    }

    /// Uma das opções de `choices` (sem diferenciar maiúsculas).
    pub fn choice<T: Copy>(&mut self, section: &str, key: &str, choices: &[(&str, T)], fallback: T) -> T {
        self.conf
            .parse_with(section, key, self.diag, |v| {
                let v = v.trim().to_ascii_lowercase();
                choices.iter().find(|(name, _)| *name == v).map(|(_, t)| *t).ok_or_else(|| {
                    let names: Vec<&str> = choices.iter().map(|(n, _)| *n).collect();
                    format!("use uma destas opções: {}", names.join(", "))
                })
            })
            .unwrap_or(fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leitor(text: &str) -> (Conf, Palette, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let conf = Conf::parse(text, "t.conf", &mut d);
        let palette = Palette::from_conf(&Conf::parse(crate::colors::DEFAULT_COLORS, "padrão", &mut d), &mut d);
        (conf, palette, d)
    }

    #[test]
    fn lados_cantos_e_sombra() {
        let (conf, palette, mut d) = leitor(
            "[caixa]\npadding = 1 2 3 4\nradius = 5 6\nshadow = background 50%\nshadow-blur = 8\nshadow-offset = -2 4\n\
             [vazia]\nshadow = \n[ruim]\npadding = 1 2 3\n",
        );
        let mut r = Reader::new(&conf, &palette, &mut d);
        let s = r.sides("caixa", "padding", Sides::default());
        assert_eq!((s.top, s.right, s.bottom, s.left), (1.0, 2.0, 3.0, 4.0));
        let c = r.corners("caixa", "radius", Corners::default());
        assert_eq!((c.top_left, c.top_right, c.bottom_right, c.bottom_left), (5.0, 5.0, 6.0, 6.0));
        let sombra = r.shadow("caixa").expect("sombra");
        assert_eq!(sombra.blur, 8.0);
        assert_eq!(sombra.offset, [-2.0, 4.0]);
        assert!((sombra.color.a - 0.5).abs() < 1e-6);
        assert_eq!(r.shadow("vazia"), None, "chave vazia não tem sombra");
        assert_eq!(r.shadow("sem"), None);
        let ext = sombra.extent();
        assert_eq!((ext.top, ext.bottom, ext.left, ext.right), (10.0, 6.0, 4.0, 12.0));
        // Valor inválido: aviso e o fallback.
        assert_eq!(r.sides("ruim", "padding", Sides::default()), Sides::default());
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
    }

    /// Conf em camadas: padrão, usuário e perfil (cada uma um texto).
    fn camadas(padrao: &str, usuario: &str, perfil: &str) -> (Conf, Palette, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(padrao, "padrão", &mut d);
        conf.merge(Conf::parse(usuario, "usuario.conf", &mut d));
        conf.merge(Conf::parse(perfil, "perfil.conf", &mut d));
        let palette = Palette::from_conf(&Conf::parse(crate::colors::DEFAULT_COLORS, "padrão", &mut d), &mut d);
        (conf, palette, d)
    }

    #[test]
    fn vazio_em_qualquer_camada_e_nao_definido_sem_aviso_extra() {
        // Usuário inválido sobre um padrão vazio: um aviso (do valor inválido), e None.
        let (conf, palette, mut d) = camadas("[s]\ncor =\ntam =\nshadow =\n", "[s]\ncor = #zz\ntam = alto\nshadow = #zz\n", "");
        let mut r = Reader::new(&conf, &palette, &mut d);
        assert_eq!(r.color_opt("s", "cor"), None);
        assert_eq!(r.length_opt("s", "tam"), None);
        assert_eq!(r.shadow("s"), None);
        assert_eq!(d.messages().len(), 3, "um aviso por valor inválido: {:?}", d.messages());
    }

    #[test]
    fn perfil_invalido_sobre_usuario_valido_vale_o_usuario() {
        let (conf, palette, mut d) = camadas(
            "[s]\ncor = accent\ntam = 4\n",
            "[s]\ncor = success\ntam = 9\n",
            "[s]\ncor = nao-existe\ntam = x\n",
        );
        let mut r = Reader::new(&conf, &palette, &mut d);
        assert_eq!(r.color_opt("s", "cor"), palette.get("success"));
        assert_eq!(r.length_opt("s", "tam"), Some(9.0));
        assert_eq!(d.messages().len(), 2, "{:?}", d.messages());
    }

    #[test]
    fn vazio_no_usuario_nao_cai_no_padrao() {
        // `chave =` no usuário é "não definido", mesmo que o padrão tenha valor.
        let (conf, palette, mut d) = camadas("[s]\ncor = accent\n", "[s]\ncor =\n", "");
        let mut r = Reader::new(&conf, &palette, &mut d);
        assert_eq!(r.color_opt("s", "cor"), None);
        assert!(d.is_empty(), "{:?}", d.messages());
    }

    #[test]
    fn sombra_com_padroes_do_vocabulario() {
        let (conf, palette, mut d) = camadas(
            "[s]\nshadow = background\n[t]\nmenu-shadow = background\nmenu-shadow-blur = 2\n",
            "",
            "",
        );
        let mut r = Reader::new(&conf, &palette, &mut d);
        let sombra = r.shadow("s").expect("sombra");
        assert_eq!((sombra.blur, sombra.offset), (SHADOW_BLUR, SHADOW_OFFSET));
        assert_eq!(sombra.blur, 16.0);
        assert_eq!(sombra.offset, [4.0, 0.0]);
        let menu = r.shadow_prefixed("t", "menu-shadow").expect("sombra com prefixo");
        assert_eq!((menu.blur, menu.offset), (2.0, [4.0, 0.0]));
        assert_eq!(r.shadow_prefixed("t", "outra"), None, "sem a chave, sem sombra");
        assert!(d.is_empty(), "{:?}", d.messages());
    }

    #[test]
    fn posicao() {
        let (conf, palette, mut d) = camadas("[s]\npos = top-left\nruim = meio\n", "[s]\npos = Bottom-Right\n", "");
        let mut r = Reader::new(&conf, &palette, &mut d);
        assert_eq!(r.placement("s", "pos", Placement::Center), Placement::BottomRight);
        assert_eq!(r.placement("s", "ausente", Placement::Center), Placement::Center);
        assert_eq!(r.placement("s", "ruim", Placement::Left), Placement::Left);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
    }
}
