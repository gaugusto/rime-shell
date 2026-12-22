//! Conversores de valores comuns dos `.conf`.

use std::time::Duration;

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
    fn misc() {
        assert_eq!(length("12px").unwrap(), 12.0);
        assert_eq!(padding("10 12").unwrap(), [10.0, 12.0]);
        assert!(boolean("talvez").is_err());
        assert_eq!(list("a, b  c"), vec!["a", "b", "c"]);
    }
}
