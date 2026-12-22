//! Memória: porcentagem usada, (MemTotal − MemAvailable) / MemTotal, de `/proc/meminfo`, e os
//! valores absolutos em GiB (`{used}` e `{total}`). Atualiza a cada intervalo (padrão 5 s).
//! Clique esquerdo roda `left-click` (sem padrão; por exemplo `alacritty -e btop`), desanexado.

use std::time::Duration;

use iced::futures::channel::mpsc::Sender;
use iced::futures::{SinkExt, Stream};
use iced::widget::svg;
use iced::{Element, Subscription, Task};
use rime_core::reader::Reader;

use super::usage::{self, Look};
use super::{Common, Context};

pub const KEYS: &[&str] = usage::KEYS;

const PATH: &str = "/proc/meminfo";
const WHAT: &str = "memória";
const DEFAULT_FORMAT: &str = "{usage}%";
const DEFAULT_INTERVAL: Duration = Duration::from_secs(5);
const MARKERS: &[&str] = &["usage", "used", "total"];
const KIB_PER_GIB: f64 = 1024.0 * 1024.0;

/// Pente de memória (RAM).
const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="2.5" y="6" width="19" height="11" rx="1.5" fill="none" stroke="black" stroke-width="2"/><path d="M6 9.5v4M10 9.5v4M14 9.5v4M18 9.5v4M6 17v3M10 17v3M14 17v3M18 17v3" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;

#[derive(Debug, Clone)]
pub enum Message {
    /// Leitura de `/proc/meminfo` (`None` = não lido).
    Usage(Option<Meminfo>),
    /// Clique esquerdo: roda `left-click`.
    Launch,
}

pub struct Memory {
    pub common: Common,
    look: Look,
    icon: svg::Handle,
    info: Option<Meminfo>,
}

impl Memory {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        let look = Look::from_conf(r, section, &common, DEFAULT_FORMAT, DEFAULT_INTERVAL, MARKERS);
        Self { common, look, icon: svg::Handle::from_memory(ICON), info: None }
    }

    /// Na recarga das cores, mantém a última leitura até a próxima.
    pub fn adopt_state(&mut self, old: &Memory) {
        self.info = old.info;
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Usage(info) => self.info = info,
            Message::Launch => self.look.launch(WHAT),
        }
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let label = label(&self.look.format, self.info);
        let color = self.look.color_for(ctx.foreground, self.info.map(|i| i.percent()));
        self.look.content(&self.icon, &label, color, &self.common, ctx.font)
    }

    /// Clique esquerdo roda `left-click` (com o cursor de mãozinha), por cima da aparência comum.
    pub fn actions<'a>(&self, element: Element<'a, Message>) -> Element<'a, Message> {
        self.look.click(element, Message::Launch)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::run_with(self.look.interval, watch).map(Message::Usage)
    }
}

/// Texto do módulo; sem leitura, cada marcador vira `--`.
fn label(format: &str, info: Option<Meminfo>) -> String {
    match info {
        Some(info) => usage::fill(
            format,
            &[
                ("usage", info.percent().to_string()),
                ("used", format!("{:.1}", info.used_gib())),
                ("total", format!("{:.1}", info.total_gib())),
            ],
        ),
        None => usage::fill(format, &[("usage", "--".into()), ("used", "--".into()), ("total", "--".into())]),
    }
}

/// Lê `/proc/meminfo` a cada intervalo; a primeira leitura sai logo no começo.
fn watch(interval: &Duration) -> impl Stream<Item = Option<Meminfo>> + use<> {
    let interval = *interval;
    iced::stream::channel(1, async move |mut out: Sender<Option<Meminfo>>| {
        let mut last_error = None;
        loop {
            let info = usage::read(PATH, WHAT, parse_meminfo, &mut last_error);
            if out.send(info).await.is_err() {
                return;
            }
            tokio::time::sleep(interval).await;
        }
    })
}

/// Campos de `/proc/meminfo` usados aqui, em kB (kibibytes, 1024 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meminfo {
    pub total_kib: u64,
    pub available_kib: u64,
}

impl Meminfo {
    /// Memória usada (total menos disponível), em kB.
    pub fn used_kib(&self) -> u64 {
        self.total_kib.saturating_sub(self.available_kib)
    }

    /// Porcentagem usada, arredondada.
    pub fn percent(&self) -> u32 {
        if self.total_kib == 0 {
            return 0;
        }
        let used = self.used_kib();
        ((used * 100 + self.total_kib / 2) / self.total_kib).min(100) as u32
    }

    pub fn used_gib(&self) -> f64 {
        self.used_kib() as f64 / KIB_PER_GIB
    }

    pub fn total_gib(&self) -> f64 {
        self.total_kib as f64 / KIB_PER_GIB
    }
}

/// Interpreta `MemTotal` e `MemAvailable` de `/proc/meminfo` (linhas `Nome: valor kB`).
pub fn parse_meminfo(text: &str) -> Result<Meminfo, String> {
    let mut total = None;
    let mut available = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let slot = match parts.next() {
            Some("MemTotal:") => &mut total,
            Some("MemAvailable:") => &mut available,
            _ => continue,
        };
        let value = parts.next().and_then(|v| v.parse::<u64>().ok());
        let unit = parts.next();
        if unit != Some("kB") {
            return Err(format!("unidade inesperada em /proc/meminfo: {line}"));
        }
        *slot = value;
    }
    let total_kib = total.ok_or_else(|| "MemTotal ausente em /proc/meminfo".to_string())?;
    let available_kib = available.ok_or_else(|| "MemAvailable ausente em /proc/meminfo".to_string())?;
    if total_kib == 0 {
        return Err("MemTotal zerado em /proc/meminfo".to_string());
    }
    Ok(Meminfo { total_kib, available_kib })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "MemTotal:       16000000 kB\nMemFree:         1000000 kB\nMemAvailable:    4000000 kB\nBuffers:          500000 kB\n";

    #[test]
    fn parses_total_and_available() {
        let info = parse_meminfo(SAMPLE).unwrap();
        assert_eq!(info, Meminfo { total_kib: 16_000_000, available_kib: 4_000_000 });
        assert_eq!(info.used_kib(), 12_000_000);
    }

    #[test]
    fn percent_is_used_over_total() {
        assert_eq!(parse_meminfo(SAMPLE).unwrap().percent(), 75);
        let almost_full = Meminfo { total_kib: 1000, available_kib: 1 };
        assert_eq!(almost_full.percent(), 100, "99,9% arredonda para 100");
        let empty = Meminfo { total_kib: 1000, available_kib: 1000 };
        assert_eq!(empty.percent(), 0);
        assert_eq!(Meminfo { total_kib: 0, available_kib: 0 }.percent(), 0, "sem divisão por zero");
    }

    #[test]
    fn gib_values_use_kib() {
        let info = Meminfo { total_kib: 16 * 1024 * 1024, available_kib: 8 * 1024 * 1024 };
        assert!((info.used_gib() - 8.0).abs() < 1e-9);
        assert!((info.total_gib() - 16.0).abs() < 1e-9);
        let real = parse_meminfo(SAMPLE).unwrap();
        assert_eq!(format!("{:.1}", real.used_gib()), "11.4");
    }

    #[test]
    fn rejects_missing_or_odd_fields() {
        assert!(parse_meminfo("MemTotal: 100 kB\n").is_err(), "falta MemAvailable");
        assert!(parse_meminfo("MemAvailable: 100 kB\n").is_err(), "falta MemTotal");
        assert!(parse_meminfo("MemTotal: 100 MB\nMemAvailable: 1 kB\n").is_err(), "unidade diferente de kB");
        assert!(parse_meminfo("MemTotal: 0 kB\nMemAvailable: 0 kB\n").is_err());
    }

    #[test]
    fn label_fills_the_markers() {
        let info = parse_meminfo(SAMPLE).unwrap();
        assert_eq!(label("{usage}%", Some(info)), "75%");
        assert_eq!(label("{used} de {total} GiB", Some(info)), "11.4 de 15.3 GiB");
        assert_eq!(label("{usage}%", None), "--%");
        assert_eq!(label("", Some(info)), "", "vazio = só o ícone");
    }
}
