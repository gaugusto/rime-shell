//! Conversores de valores comuns dos `.conf`.

use std::time::Duration;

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
pub fn duration(v: &str) -> Result<Duration, String> {
    let v = v.trim();
    if let Ok(secs) = v.parse::<f64>() {
        return (secs >= 0.0).then(|| Duration::from_secs_f64(secs)).ok_or_else(|| "duração negativa".into());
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
        total += Duration::from_secs_f64(secs);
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
    fn misc() {
        assert_eq!(length("12px").unwrap(), 12.0);
        assert_eq!(padding("10 12").unwrap(), [10.0, 12.0]);
        assert!(boolean("talvez").is_err());
        assert_eq!(list("a, b  c"), vec!["a", "b", "c"]);
    }
}
