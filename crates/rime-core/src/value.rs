//! Conversores de valores comuns dos `.conf`.

use std::time::Duration;

use crate::colors::Color;

/// Teto de uma duração: cem anos em segundos. O `Instant` guarda segundos em i64, então um
/// valor perto do limite do `Duration` (u64) estoura ao somar ao relógio (`now() + d`).
const TETO_SEGUNDOS: f64 = 3_153_600_000.0;

/// Número não negativo, com `px` opcional: `12`, `12px`, `1.5`.
pub fn length(v: &str) -> Result<f32, String> {
    let v = v.trim();
    let n = v.strip_suffix("px").unwrap_or(v).trim();
    n.parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .ok_or_else(|| "tamanho inválido (use um número, ex.: 12 ou 12px)".into())
}

/// Um ou dois tamanhos: `10` ou `10 12` → [vertical, horizontal].
pub fn padding(v: &str) -> Result<[f32; 2], String> {
    let parts: Vec<&str> = v.split_whitespace().collect();
    match parts.as_slice() {
        [all] => {
            let n = length(all)?;
            Ok([n, n])
        }
        [vert, horiz] => Ok([length(vert)?, length(horiz)?]),
        _ => Err("use um ou dois valores (vertical horizontal)".into()),
    }
}

/// Quatro lados (cima, direita, baixo, esquerda), em pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sides {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Sides {
    /// Espaço total na horizontal (esquerda + direita).
    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    /// Espaço total na vertical (cima + baixo).
    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}

/// Um, dois ou quatro valores: `10` (todos), `10 12` (vertical horizontal) ou
/// `1 2 3 4` (cima direita baixo esquerda), como no CSS.
pub fn sides(v: &str) -> Result<Sides, String> {
    let n: Vec<f32> = v.split_whitespace().map(length).collect::<Result<_, _>>()?;
    match n.as_slice() {
        [all] => Ok(Sides { top: *all, right: *all, bottom: *all, left: *all }),
        [vert, horiz] => Ok(Sides { top: *vert, right: *horiz, bottom: *vert, left: *horiz }),
        [top, right, bottom, left] => Ok(Sides { top: *top, right: *right, bottom: *bottom, left: *left }),
        _ => Err("use um, dois ou quatro valores (cima direita baixo esquerda)".into()),
    }
}

/// Raios dos quatro cantos, em pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

/// Um, dois ou quatro valores: `12` (todos), `12 4` (cima-esquerda e cima-direita; baixo
/// igual ao de cima) ou `1 2 3 4` (cima-esquerda, cima-direita, baixo-direita, baixo-esquerda).
pub fn corners(v: &str) -> Result<Corners, String> {
    let n: Vec<f32> = v.split_whitespace().map(length).collect::<Result<_, _>>()?;
    match n.as_slice() {
        [all] => Ok(Corners { top_left: *all, top_right: *all, bottom_right: *all, bottom_left: *all }),
        [top, bottom] => Ok(Corners { top_left: *top, top_right: *top, bottom_right: *bottom, bottom_left: *bottom }),
        [tl, tr, br, bl] => Ok(Corners { top_left: *tl, top_right: *tr, bottom_right: *br, bottom_left: *bl }),
        _ => Err("use um, dois ou quatro valores (cima-esquerda cima-direita baixo-direita baixo-esquerda)".into()),
    }
}

/// Deslocamento de dois números, `vertical horizontal`, que aceita negativos: `-4 2`.
/// Devolve `[vertical, horizontal]`, como [`padding`].
pub fn offset(v: &str) -> Result<[f32; 2], String> {
    let parts: Vec<&str> = v.split_whitespace().collect();
    let num = |s: &str| -> Result<f32, String> {
        s.parse::<f32>().ok().filter(|n| n.is_finite()).ok_or_else(|| "deslocamento inválido (use dois números, ex.: 0 4)".into())
    };
    match parts.as_slice() {
        [vert, horiz] => Ok([num(vert)?, num(horiz)?]),
        _ => Err("use dois valores: vertical horizontal (ex.: 0 4)".into()),
    }
}

/// Sombra de uma caixa: cor da paleta, desfoque e deslocamento `[vertical, horizontal]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub blur: f32,
    pub offset: [f32; 2],
}

impl Shadow {
    /// Quanto a sombra passa de cada lado da caixa: o desfoque, mais ou menos o deslocamento
    /// naquele sentido (nunca negativo). Use para reservar espaço ao redor do conteúdo.
    pub fn extent(&self) -> Sides {
        let [dy, dx] = self.offset;
        Sides {
            top: (self.blur - dy).max(0.0),
            right: (self.blur + dx).max(0.0),
            bottom: (self.blur + dy).max(0.0),
            left: (self.blur - dx).max(0.0),
        }
    }
}

/// Uma das nove posições de um painel ou de um elemento na tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Placement {
    /// Alinhamento horizontal da posição (`Center` no meio de cima e de baixo).
    #[cfg(feature = "iced")]
    pub fn horizontal(self) -> iced::alignment::Horizontal {
        use iced::alignment::Horizontal as H;
        match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => H::Left,
            Self::TopRight | Self::Right | Self::BottomRight => H::Right,
            Self::Top | Self::Center | Self::Bottom => H::Center,
        }
    }

    /// Alinhamento vertical da posição (`Center` no meio da esquerda e da direita).
    #[cfg(feature = "iced")]
    pub fn vertical(self) -> iced::alignment::Vertical {
        use iced::alignment::Vertical as V;
        match self {
            Self::TopLeft | Self::Top | Self::TopRight => V::Top,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => V::Bottom,
            Self::Left | Self::Center | Self::Right => V::Center,
        }
    }
}

/// Posição com um dos nomes `top-left`, `top`, `top-right`, `left`, `center`, `right`,
/// `bottom-left`, `bottom`, `bottom-right`.
pub fn placement(v: &str) -> Result<Placement, String> {
    Ok(match v.trim().to_ascii_lowercase().as_str() {
        "top-left" => Placement::TopLeft,
        "top" => Placement::Top,
        "top-right" => Placement::TopRight,
        "left" => Placement::Left,
        "center" => Placement::Center,
        "right" => Placement::Right,
        "bottom-left" => Placement::BottomLeft,
        "bottom" => Placement::Bottom,
        "bottom-right" => Placement::BottomRight,
        _ => {
            return Err(
                "use uma posição: top-left, top, top-right, left, center, right, bottom-left, bottom ou bottom-right".into(),
            );
        }
    })
}

#[cfg(feature = "iced")]
impl From<Sides> for iced::Padding {
    fn from(s: Sides) -> Self {
        iced::Padding { top: s.top, right: s.right, bottom: s.bottom, left: s.left }
    }
}

#[cfg(feature = "iced")]
impl From<Corners> for iced::border::Radius {
    fn from(c: Corners) -> Self {
        iced::border::Radius {
            top_left: c.top_left,
            top_right: c.top_right,
            bottom_right: c.bottom_right,
            bottom_left: c.bottom_left,
        }
    }
}

#[cfg(feature = "iced")]
impl From<Shadow> for iced::Shadow {
    fn from(s: Shadow) -> Self {
        iced::Shadow {
            color: s.color.into(),
            offset: iced::Vector::new(s.offset[1], s.offset[0]),
            blur_radius: s.blur,
        }
    }
}

pub fn integer(v: &str) -> Result<i64, String> {
    v.trim().parse().map_err(|_| "número inteiro inválido".into())
}

pub fn boolean(v: &str) -> Result<bool, String> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "sim" => Ok(true),
        "false" | "no" | "off" | "0" | "não" | "nao" => Ok(false),
        _ => Err("use true ou false".into()),
    }
}

/// Duração: `500ms`, `30s`, `5m`, `1h`, combinações (`1m30s`) ou número puro em segundos.
/// Valores que não cabem em `Duration` (ou NaN, ou negativos) viram erro, nunca pânico.
pub fn duration(v: &str) -> Result<Duration, String> {
    const GRANDE: &str = "duração grande demais";
    let v = v.trim();
    if let Ok(secs) = v.parse::<f64>() {
        if secs.is_nan() {
            return Err("duração inválida (ex.: 30s, 5m, 1m30s)".into());
        }
        if secs < 0.0 {
            return Err("duração negativa".into());
        }
        if secs > TETO_SEGUNDOS {
            return Err(GRANDE.into());
        }
        return Ok(Duration::from_secs_f64(secs));
    }
    let mut total = Duration::ZERO;
    let mut num = String::new();
    let mut chars = v.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let unit = if c == 'm' && chars.peek() == Some(&'s') {
            chars.next();
            "ms"
        } else {
            match c {
                'h' => "h",
                'm' => "m",
                's' => "s",
                _ => return Err(format!("unidade inválida: {c} (use ms, s, m ou h)")),
            }
        };
        let n: f64 = num.parse().map_err(|_| "número inválido na duração".to_string())?;
        num.clear();
        let secs = match unit {
            "ms" => n / 1000.0,
            "s" => n,
            "m" => n * 60.0,
            _ => n * 3600.0,
        };
        // `inf` também cai aqui, antes de `from_secs_f64` (que entraria em pânico).
        if secs > TETO_SEGUNDOS {
            return Err(GRANDE.to_string());
        }
        total = total
            .checked_add(Duration::from_secs_f64(secs))
            .filter(|t| t.as_secs_f64() <= TETO_SEGUNDOS)
            .ok_or_else(|| GRANDE.to_string())?;
        any = true;
    }
    if !num.is_empty() || !any {
        return Err("duração inválida (ex.: 30s, 5m, 1m30s)".into());
    }
    Ok(total)
}

/// Peso de fonte: `100`–`900` ou nome (thin, light, normal, medium, semibold, bold, black…).
pub fn font_weight(v: &str) -> Result<u16, String> {
    let v = v.trim().to_ascii_lowercase();
    let w = match v.as_str() {
        "thin" => 100,
        "extralight" | "extra-light" => 200,
        "light" => 300,
        "normal" | "regular" => 400,
        "medium" => 500,
        "semibold" | "semi-bold" => 600,
        "bold" => 700,
        "extrabold" | "extra-bold" => 800,
        "black" => 900,
        n => match n.parse::<u16>() {
            Ok(n) if (100..=900).contains(&n) => n,
            _ => return Err("peso de fonte inválido (use normal, semibold, bold… ou 100 a 900)".into()),
        },
    };
    Ok(w)
}

/// Lista separada por vírgulas ou espaços: `clock, workspaces battery`.
pub fn list(v: &str) -> Vec<String> {
    v.split([',', ' ', '\t']).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(duration("1m30s").unwrap(), Duration::from_secs(90));
        assert_eq!(duration("500ms").unwrap(), Duration::from_millis(500));
        assert_eq!(duration("2h").unwrap(), Duration::from_secs(7200));
        assert_eq!(duration("15").unwrap(), Duration::from_secs(15));
        assert!(duration("5x").is_err());
        assert!(duration("5m3").is_err());
    }

    #[test]
    fn teto_de_cem_anos() {
        let teto = Duration::from_secs(3_153_600_000);
        for v in ["3153600000", "3153600000s", "1000000000s1000000000s1153600000s", "52560000m", "876000h"] {
            assert_eq!(duration(v), Ok(teto), "valor {v}");
        }
        for v in ["3153600001", "3153600001s", "1e19", "10000000000000000000s", "3000000000s1000000000s"] {
            assert_eq!(duration(v), Err("duração grande demais".into()), "valor {v}");
        }
        // Somar ao relógio não pode entrar em pânico.
        let _ = std::time::Instant::now() + duration("3153600000s").unwrap();
    }

    #[test]
    fn duracao_absurda_vira_erro_sem_panico() {
        for v in ["inf", "infinity", "1e30", "99999999999999999999999h", "1e400", "9".repeat(400).as_str()] {
            assert_eq!(duration(v), Err("duração grande demais".into()), "valor {v}");
        }
        // Dois termos que cabem sozinhos, mas a soma estoura Duration (u64 de segundos).
        assert_eq!(
            duration("10000000000000000000s10000000000000000000s"),
            Err("duração grande demais".into())
        );
    }

    #[test]
    fn duracao_negativa_e_nan() {
        assert_eq!(duration("-5"), Err("duração negativa".into()));
        assert_eq!(duration("-inf"), Err("duração negativa".into()));
        assert!(duration("nan").is_err());
        assert!(duration("NaN").is_err());
        assert_eq!(duration("0"), Ok(Duration::ZERO));
    }

    #[test]
    fn duracoes_validas_continuam_iguais() {
        assert_eq!(duration("1.5"), Ok(Duration::from_millis(1500)));
        assert_eq!(duration("1h30m"), Ok(Duration::from_secs(5400)));
        assert_eq!(duration("1m30s500ms"), Ok(Duration::from_millis(90_500)));
        assert_eq!(duration(" 2m "), Ok(Duration::from_secs(120)));
    }

    #[test]
    fn lados_e_cantos() {
        let s = sides("1 2 3 4").unwrap();
        assert_eq!((s.top, s.right, s.bottom, s.left), (1.0, 2.0, 3.0, 4.0));
        assert_eq!(s.horizontal(), 6.0);
        assert_eq!(s.vertical(), 4.0);
        assert_eq!(sides("10").unwrap(), Sides { top: 10.0, right: 10.0, bottom: 10.0, left: 10.0 });
        assert_eq!(sides("3 5").unwrap().left, 5.0);
        assert!(sides("1 2 3").is_err());
        assert!(sides("1 2 3 4 5").is_err());
        assert!(sides("-1").is_err());

        let c = corners("1 2 3 4").unwrap();
        assert_eq!((c.top_left, c.top_right, c.bottom_right, c.bottom_left), (1.0, 2.0, 3.0, 4.0));
        let c = corners("8 2").unwrap();
        assert_eq!((c.top_left, c.top_right, c.bottom_right, c.bottom_left), (8.0, 8.0, 2.0, 2.0));
        assert_eq!(corners("6").unwrap().bottom_left, 6.0);
        assert!(corners("1 2 3").is_err());
    }

    #[test]
    fn deslocamento_aceita_negativo() {
        assert_eq!(offset("-4 2").unwrap(), [-4.0, 2.0]);
        assert_eq!(offset("0 0").unwrap(), [0.0, 0.0]);
        assert!(offset("4").is_err());
        assert!(offset("1 2 3").is_err());
        assert!(offset("a b").is_err());
    }

    #[test]
    fn extensao_da_sombra() {
        let sombra = Shadow { color: Color::BLACK, blur: 10.0, offset: [2.0, -3.0] };
        let e = sombra.extent();
        assert_eq!((e.top, e.right, e.bottom, e.left), (8.0, 7.0, 12.0, 13.0));
        // Sem desfoque e sem deslocamento, não passa de nada.
        let seca = Shadow { color: Color::BLACK, blur: 0.0, offset: [0.0, 0.0] };
        assert_eq!(seca.extent(), Sides::default());
    }

    #[test]
    fn posicoes() {
        assert_eq!(placement("top-left").unwrap(), Placement::TopLeft);
        assert_eq!(placement(" Center ").unwrap(), Placement::Center);
        assert_eq!(placement("bottom-right").unwrap(), Placement::BottomRight);
        assert!(placement("meio").is_err());
        assert!(placement("").is_err());
        #[cfg(feature = "iced")]
        {
            assert_eq!(Placement::BottomLeft.horizontal(), iced::alignment::Horizontal::Left);
            assert_eq!(Placement::BottomLeft.vertical(), iced::alignment::Vertical::Bottom);
            assert_eq!(Placement::Left.vertical(), iced::alignment::Vertical::Center);
            assert_eq!(Placement::Top.horizontal(), iced::alignment::Horizontal::Center);
        }
    }

    #[test]
    fn misc() {
        assert_eq!(length("12px").unwrap(), 12.0);
        assert_eq!(padding("10 12").unwrap(), [10.0, 12.0]);
        assert!(boolean("talvez").is_err());
        assert_eq!(list("a, b  c"), vec!["a", "b", "c"]);
    }
}
