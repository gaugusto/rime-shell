//! Parte comum dos módulos de uso (CPU e memória): ícone, texto com marcadores, cor por
//! limite, comando do clique e intervalo de leitura. Cada módulo fica só com a leitura do
//! próprio dado (`/proc/stat`, `/proc/meminfo`) e com o estado que ela pede.
//!
//! Leitura por intervalo: diferente do relógio e do áudio, o uso da CPU e da memória não tem
//! evento do sistema para avisar a mudança, então a assinatura de cada módulo lê o arquivo a
//! cada `interval`. Uma assinatura por instância de módulo (não por barra): as barras só
//! desenham o que o módulo já leu.

use std::time::Duration;

use iced::widget::{mouse_area, row, svg, text};
use iced::{mouse, Alignment, Color, Element, Font};
use rime_core::reader::Reader;
use rime_core::value;

use super::{spawn, Common};

/// Chaves próprias dos dois módulos de uso.
pub const KEYS: &[&str] = &[
    "format",
    "interval",
    "warning",
    "critical",
    "icon-size",
    "show-icon",
    "icon-color",
    "icon-position",
    "show-text",
    "spacing",
    "warning-foreground",
    "critical-foreground",
    "left-click",
];

/// Menor intervalo de leitura aceito: mais curto que isso só gasta CPU à toa.
pub const MIN_INTERVAL: Duration = Duration::from_millis(500);

/// Qual faixa de cor a porcentagem está.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Warning,
    Critical,
}

/// Faixa da porcentagem: `critical` a partir de `critical`, `warning` a partir de `warning`
/// (o próprio limite já conta como alerta).
pub fn tone_for(percent: u32, warning: u32, critical: u32) -> Tone {
    if percent >= critical {
        Tone::Critical
    } else if percent >= warning {
        Tone::Warning
    } else {
        Tone::Normal
    }
}

/// Aparência e opções comuns aos módulos de uso.
pub struct Look {
    pub interval: Duration,
    /// Texto com marcadores; vazio = só o ícone.
    pub format: String,
    pub icon_size: f32,
    /// Ícone: mostrar, cor (`None` = a do texto) e lado (`true` = à direita do texto).
    pub show_icon: bool,
    pub icon_color: Option<Color>,
    pub icon_right: bool,
    /// Texto (o `format`) junto do ícone.
    pub show_text: bool,
    pub spacing: f32,
    pub warning: u32,
    pub critical: u32,
    pub warning_color: Color,
    pub critical_color: Color,
    /// Comando do clique esquerdo; `None` = sem ação.
    pub left_click: Option<String>,
}

impl Look {
    /// `default_format` e `markers` são o que o módulo aceita no `format`; um marcador fora
    /// da lista vira aviso e o padrão continua.
    pub fn from_conf(
        r: &mut Reader,
        section: &str,
        common: &Common,
        default_format: &str,
        default_interval: Duration,
        markers: &[&str],
    ) -> Self {
        let format = r
            .conf
            .parse_with(section, "format", r.diag, |v| check_format(v, markers).map(|()| v.trim().to_string()))
            .unwrap_or_else(|| default_format.to_string());
        let interval = r
            .conf
            .parse_with(section, "interval", r.diag, |v| {
                let interval = value::duration(v)?;
                if interval < MIN_INTERVAL {
                    Err(format!("use no mínimo {} ms", MIN_INTERVAL.as_millis()))
                } else {
                    Ok(interval)
                }
            })
            .unwrap_or(default_interval);
        Self {
            interval,
            format,
            icon_size: r.length_opt(section, "icon-size").unwrap_or(common.font_size + 3.0).max(6.0),
            show_icon: r.boolean(section, "show-icon", true),
            icon_color: r.color_opt(section, "icon-color").map(Into::into),
            icon_right: r.choice(section, "icon-position", &[("left", false), ("right", true)], false),
            show_text: r.boolean(section, "show-text", true),
            spacing: r.length(section, "spacing", 4.0),
            warning: r.integer(section, "warning", 0..=100, 70) as u32,
            critical: r.integer(section, "critical", 0..=100, 90) as u32,
            warning_color: r.color_opt(section, "warning-foreground").map(Into::into).unwrap_or(common.foreground),
            critical_color: r.color_opt(section, "critical-foreground").map(Into::into).unwrap_or(common.foreground),
            left_click: r.string(section, "left-click"),
        }
    }

    /// Cor do ícone e do texto: a normal sem dado ou abaixo do limite de aviso.
    pub fn color_for(&self, normal: Color, percent: Option<u32>) -> Color {
        match percent.map(|p| tone_for(p, self.warning, self.critical)) {
            Some(Tone::Critical) => self.critical_color,
            Some(Tone::Warning) => self.warning_color,
            Some(Tone::Normal) | None => normal,
        }
    }

    /// Ícone à esquerda e texto à direita (ou o contrário, com `icon-position`). `label` já vem
    /// com os marcadores preenchidos. Só o conteúdo: o clique é de [`Look::click`].
    pub fn content<'a, M: 'a>(
        &self,
        icon: &svg::Handle,
        label: &str,
        color: Color,
        common: &Common,
        font: Font,
    ) -> Element<'a, M> {
        let icon_color = self.icon_color.unwrap_or(color);
        let symbol = self.show_icon.then(|| {
            svg(icon.clone())
                .width(self.icon_size)
                .height(self.icon_size)
                .style(move |_, _| svg::Style { color: Some(icon_color) })
        });
        let label = (self.show_text && !self.format.is_empty())
            .then(|| text(label.to_string()).size(common.font_size).font(font).color(color));
        let mut content = row![].spacing(self.spacing).align_y(Alignment::Center);
        let parts: Vec<Element<'a, M>> = match (symbol, label) {
            (Some(i), Some(t)) if self.icon_right => vec![t.into(), i.into()],
            (Some(i), Some(t)) => vec![i.into(), t.into()],
            (Some(i), None) => vec![i.into()],
            (None, Some(t)) => vec![t.into()],
            (None, None) => Vec::new(),
        };
        for part in parts {
            content = content.push(part);
        }
        content.into()
    }

    /// Clique esquerdo (`launch`, só com `left-click`) e cursor de mãozinha, por cima da
    /// aparência comum.
    pub fn click<'a, M: Clone + 'a>(&self, element: Element<'a, M>, launch: M) -> Element<'a, M> {
        let area = mouse_area(element).interaction(mouse::Interaction::Pointer);
        if self.left_click.is_some() { area.on_press(launch).into() } else { area.into() }
    }

    /// Roda o comando do clique esquerdo, desanexado. `quem` identifica o módulo no erro.
    pub fn launch(&self, quem: &'static str) {
        if let Some(command) = &self.left_click {
            spawn::detached(command, quem);
        }
    }
}

/// Troca cada `{nome}` de `values` pelo valor correspondente. Marcador que não está na lista
/// fica como está (quem chama já validou o formato com [`check_format`]).
pub fn fill(format: &str, values: &[(&str, String)]) -> String {
    let mut out = format.to_string();
    for (name, value) in values {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Confere se todo `{marcador}` do formato está em `markers`. Chaves sem fechamento são texto
/// comum.
pub fn check_format(format: &str, markers: &[&str]) -> Result<(), String> {
    let mut rest = format;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let name = &after[..close];
        if !markers.contains(&name) {
            let known: Vec<String> = markers.iter().map(|m| format!("{{{m}}}")).collect();
            return Err(format!("marcador desconhecido {{{name}}}; use {}", known.join(", ")));
        }
        rest = &after[close + 1..];
    }
    Ok(())
}

/// Lê e interpreta um arquivo do `/proc`. Uma falha vai para o stderr uma vez, até a leitura
/// voltar a dar certo (`last_error` guarda o último erro impresso).
pub fn read<T>(
    path: &str,
    quem: &str,
    parse: fn(&str) -> Result<T, String>,
    last_error: &mut Option<String>,
) -> Option<T> {
    let result = std::fs::read_to_string(path).map_err(|e| format!("não foi possível ler {path}: {e}")).and_then(|t| parse(&t));
    match result {
        Ok(value) => {
            *last_error = None;
            Some(value)
        }
        Err(e) => {
            if last_error.as_deref() != Some(e.as_str()) {
                eprintln!("{}: {quem}: {e}", crate::PROGRAM);
                *last_error = Some(e);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(warning: u32, critical: u32) -> Look {
        Look {
            interval: Duration::from_secs(2),
            format: "{usage}%".into(),
            icon_size: 16.0,
            show_icon: true,
            icon_color: None,
            icon_right: false,
            show_text: true,
            spacing: 4.0,
            warning,
            critical,
            warning_color: Color::from_rgb(1.0, 0.0, 0.0),
            critical_color: Color::from_rgb(0.0, 0.0, 1.0),
            left_click: None,
        }
    }

    #[test]
    fn tone_follows_the_limits() {
        assert_eq!(tone_for(69, 70, 90), Tone::Normal);
        assert_eq!(tone_for(70, 70, 90), Tone::Warning, "o limite já é alerta");
        assert_eq!(tone_for(89, 70, 90), Tone::Warning);
        assert_eq!(tone_for(90, 70, 90), Tone::Critical);
        assert_eq!(tone_for(100, 70, 90), Tone::Critical);
        // Crítico igual ao aviso: vale o crítico.
        assert_eq!(tone_for(80, 80, 80), Tone::Critical);
    }

    #[test]
    fn color_is_chosen_by_limit() {
        let normal = Color::from_rgb(0.5, 0.5, 0.5);
        let l = look(70, 90);
        assert_eq!(l.color_for(normal, Some(10)), normal);
        assert_eq!(l.color_for(normal, Some(75)), l.warning_color);
        assert_eq!(l.color_for(normal, Some(95)), l.critical_color);
        assert_eq!(l.color_for(normal, None), normal, "sem leitura, cor normal");
    }

    #[test]
    fn format_fills_the_markers() {
        assert_eq!(fill("{usage}%", &[("usage", "42".into())]), "42%");
        let values = [("usage", "12".into()), ("used", "7.3".into()), ("total", "15.6".into())];
        assert_eq!(fill("{usage}% ({used}/{total} GiB)", &values), "12% (7.3/15.6 GiB)");
        assert_eq!(fill("sem marca", &values), "sem marca");
    }

    #[test]
    fn unknown_marker_is_an_error() {
        assert!(check_format("{usage}%", &["usage"]).is_ok());
        assert!(check_format("", &["usage"]).is_ok(), "vazio = só o ícone");
        assert!(check_format("sem chave {", &["usage"]).is_ok(), "chave sem fechamento é texto");
        let err = check_format("{usag}%", &["usage"]).unwrap_err();
        assert!(err.contains("{usag}") && err.contains("{usage}"), "{err}");
    }
}
