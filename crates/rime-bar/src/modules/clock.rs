//! Relógio: data e hora no formato do strftime. Clique esquerdo roda `left-click` (padrão
//! `rime-calendar --output {output}`, desanexado); clique direito alterna para `format-alt`.

use std::time::Duration;

use chrono::format::{Item, StrftimeItems};
use chrono::{Local, Locale, Timelike};
use iced::widget::{mouse_area, text};
use iced::{mouse, Element, Subscription, Task};
use rime_core::reader::Reader;

use super::{spawn, Common, Context};

pub const KEYS: &[&str] = &["format", "format-alt", "locale", "left-click"];

const DEFAULT_FORMAT: &str = "%a %d %b  %H:%M";
const DEFAULT_LEFT_CLICK: &str = "rime-calendar --output {output}";

#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    /// Clique direito: alterna o formato alternativo.
    Toggle,
    /// Clique esquerdo: roda `left-click` no monitor `output` (a barra que foi clicada).
    Launch { output: String },
}

pub struct Clock {
    pub common: Common,
    format: String,
    format_alt: Option<String>,
    locale: Locale,
    /// Comando do clique esquerdo, com `{output}` ainda não substituído (`None` = sem ação).
    left_click: Option<String>,
    alt: bool,
    text: String,
}

/// Com que frequência o texto muda, para acordar só quando precisa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Precision {
    Second,
    Minute,
}

impl Clock {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        let format = r
            .conf
            .parse_with(section, "format", r.diag, |v| validate(v).map(|_| v.to_string()))
            .unwrap_or_else(|| DEFAULT_FORMAT.to_string());
        let format_alt = r.conf.parse_with(section, "format-alt", r.diag, |v| {
            if v.trim().is_empty() { Ok(None) } else { validate(v).map(|_| Some(v.to_string())) }
        });
        let locale = r
            .conf
            .parse_with(section, "locale", r.diag, |v| {
                if v.trim().is_empty() { Ok(system_locale()) } else { parse_locale(v) }
            })
            .unwrap_or_else(system_locale);
        // Ausente = padrão; presente e vazia = nenhuma ação no clique esquerdo.
        let left_click = match r.conf.get(section, "left-click") {
            None => Some(DEFAULT_LEFT_CLICK.to_string()),
            Some(v) if v.trim().is_empty() => None,
            Some(v) => Some(v.trim().to_string()),
        };
        let mut clock = Self {
            common,
            format,
            format_alt: format_alt.flatten(),
            locale,
            left_click,
            alt: false,
            text: String::new(),
        };
        clock.refresh();
        clock
    }

    /// Na recarga das cores o relógio é refeito; o formato alternativo escolhido no clique
    /// continua valendo (se o novo `.conf` ainda tiver `format-alt`).
    pub fn adopt_state(&mut self, old: &Clock) {
        self.alt = old.alt && self.format_alt.is_some();
        self.refresh();
    }

    fn current_format(&self) -> &str {
        match (&self.format_alt, self.alt) {
            (Some(alt), true) => alt,
            _ => &self.format,
        }
    }

    fn refresh(&mut self) {
        self.text = Local::now().format_localized(self.current_format(), self.locale).to_string();
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {}
            Message::Toggle => self.alt = !self.alt && self.format_alt.is_some(),
            Message::Launch { output } => {
                if let Some(template) = &self.left_click {
                    spawn::detached(&command_for(template, &output), "relógio");
                }
            }
        }
        self.refresh();
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let label = text(&self.text).size(self.common.font_size).font(ctx.font).color(self.common.foreground);
        let mut area = mouse_area(label);
        if self.left_click.is_some() {
            area = area.on_press(Message::Launch { output: ctx.output.to_string() });
        }
        if self.format_alt.is_some() {
            area = area.on_right_press(Message::Toggle);
        }
        if self.left_click.is_some() || self.format_alt.is_some() {
            area = area.interaction(mouse::Interaction::Pointer);
        }
        area.into()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let precision = if has_seconds(self.current_format()) { Precision::Second } else { Precision::Minute };
        Subscription::run_with(precision, ticks).map(|()| Message::Tick)
    }
}

/// Um tique no começo de cada segundo ou minuto (alinhado ao relógio, não ao início do programa).
fn ticks(precision: &Precision) -> impl iced::futures::Stream<Item = ()> + use<> {
    let precision = *precision;
    iced::stream::channel(1, async move |mut out: iced::futures::channel::mpsc::Sender<()>| {
        use iced::futures::SinkExt;
        loop {
            let now = Local::now();
            let into_second = Duration::from_nanos(now.nanosecond() as u64 % 1_000_000_000);
            let mut wait = Duration::from_secs(1).saturating_sub(into_second);
            if precision == Precision::Minute {
                wait += Duration::from_secs(59 - now.second().min(59) as u64);
            }
            // Um pouco depois da virada, para nunca mostrar o minuto anterior.
            tokio::time::sleep(wait + Duration::from_millis(5)).await;
            if out.send(()).await.is_err() {
                return;
            }
        }
    })
}

fn has_seconds(format: &str) -> bool {
    StrftimeItems::new(format).any(|item| {
        matches!(
            item,
            Item::Numeric(chrono::format::Numeric::Second | chrono::format::Numeric::Timestamp, _)
                | Item::Fixed(chrono::format::Fixed::Nanosecond)
        )
    }) || ["%T", "%X", "%r", "%c", "%+"].iter().any(|s| format.contains(s))
}

/// Troca `{output}` pelo nome do monitor. O nome vem do niri (ex.: `DP-1`), sem espaços.
fn command_for(template: &str, output: &str) -> String {
    template.replace("{output}", output)
}

/// Formato inválido faria o chrono entrar em pânico na hora de desenhar; aqui vira aviso.
fn validate(format: &str) -> Result<(), String> {
    if StrftimeItems::new(format).any(|item| matches!(item, Item::Error)) {
        Err(format!("formato de data inválido: {format:?}"))
    } else {
        Ok(())
    }
}

fn parse_locale(name: &str) -> Result<Locale, String> {
    let base = name.trim().split(['.', '@']).next().unwrap_or("");
    Locale::try_from(base).map_err(|_| format!("locale desconhecido: {name} (ex.: pt_BR, en_US)"))
}

/// Locale das variáveis de ambiente (LC_ALL, LC_TIME, LANG), ou POSIX.
fn system_locale() -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty())
        .and_then(|v| parse_locale(&v).ok())
        .unwrap_or(Locale::POSIX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Color;

    #[test]
    fn formats() {
        assert!(validate("%a %d %b  %H:%M").is_ok());
        assert!(validate("%Q").is_err());
        assert!(has_seconds("%H:%M:%S"));
        assert!(has_seconds("%T"));
        assert!(!has_seconds("%a %d %b  %H:%M"));
    }

    #[test]
    fn output_placeholder() {
        assert_eq!(command_for(DEFAULT_LEFT_CLICK, "DP-1"), "rime-calendar --output DP-1");
        assert_eq!(command_for("pavucontrol", "DP-1"), "pavucontrol");
        assert_eq!(command_for("x {output} {output}", "DP-2"), "x DP-2 DP-2");
    }

    #[test]
    fn adopt_state_keeps_alt_format() {
        let common = Common {
            foreground: Color::WHITE,
            background: None,
            padding: [0.0, 0.0],
            radius: 0.0,
            font_size: 13.0,
        };
        let clock = |format_alt: Option<&str>, alt: bool| Clock {
            common,
            format: DEFAULT_FORMAT.to_string(),
            format_alt: format_alt.map(str::to_string),
            locale: Locale::POSIX,
            left_click: None,
            alt,
            text: String::new(),
        };
        let old = clock(Some("%d/%m/%Y"), true);
        let mut new = clock(Some("%d/%m/%Y"), false);
        new.adopt_state(&old);
        assert!(new.alt, "o formato alternativo sobrevive à recarga");
        assert!(!new.text.is_empty());
        // Sem format-alt no novo .conf, volta ao formato padrão.
        let mut gone = clock(None, false);
        gone.adopt_state(&old);
        assert!(!gone.alt);
    }

    #[test]
    fn locales() {
        assert_eq!(parse_locale("pt_BR.UTF-8").unwrap(), Locale::pt_BR);
        assert!(parse_locale("xx_YY").is_err());
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        assert_eq!(date.format_localized("%A, %d de %B", Locale::pt_BR).to_string(), "domingo, 20 de dezembro");
    }
}
