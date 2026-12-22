//! CPU: porcentagem de uso total no último intervalo, pelas diferenças da linha `cpu` de
//! `/proc/stat`. Clique esquerdo roda `left-click` (sem padrão; por exemplo
//! `alacritty -e btop`), desanexado.
//!
//! A primeira porcentagem precisa de duas leituras: a assinatura faz uma segunda leitura
//! rápida (`FIRST_GAP`) logo no começo, em vez de mostrar `--` por um intervalo inteiro.

use std::time::Duration;

use iced::futures::channel::mpsc::Sender;
use iced::futures::{SinkExt, Stream};
use iced::widget::svg;
use iced::{Element, Subscription, Task};
use rime_core::reader::Reader;

use super::usage::{self, Look};
use super::{Common, Context};

pub const KEYS: &[&str] = usage::KEYS;

const PATH: &str = "/proc/stat";
const WHAT: &str = "uso de CPU";
const DEFAULT_FORMAT: &str = "{usage}%";
const DEFAULT_INTERVAL: Duration = Duration::from_secs(2);
const MARKERS: &[&str] = &["usage"];
/// Espera até a segunda leitura do começo, para já mostrar uma porcentagem.
const FIRST_GAP: Duration = Duration::from_millis(250);

/// Chip de processador (contorno, núcleo e pinos).
const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" rx="1.5" fill="none" stroke="black" stroke-width="2"/><rect x="10" y="10" width="4" height="4" fill="black"/><path d="M9 2.5v2.5M15 2.5v2.5M9 19v2.5M15 19v2.5M2.5 9h2.5M2.5 15h2.5M19 9h2.5M19 15h2.5" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;

#[derive(Debug, Clone)]
pub enum Message {
    /// Porcentagem do último intervalo (`None` = `/proc/stat` não lido).
    Usage(Option<u32>),
    /// Clique esquerdo: roda `left-click`.
    Launch,
}

pub struct Cpu {
    pub common: Common,
    look: Look,
    icon: svg::Handle,
    usage: Option<u32>,
}

impl Cpu {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        let look = Look::from_conf(r, section, &common, DEFAULT_FORMAT, DEFAULT_INTERVAL, MARKERS);
        Self { common, look, icon: svg::Handle::from_memory(ICON), usage: None }
    }

    /// Na recarga das cores, mantém a última porcentagem até a próxima leitura.
    pub fn adopt_state(&mut self, old: &Cpu) {
        self.usage = old.usage;
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Usage(usage) => self.usage = usage,
            Message::Launch => self.look.launch(WHAT),
        }
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &Context<'a>) -> Element<'a, Message> {
        let percent = self.usage.map_or_else(|| "--".to_string(), |u| u.to_string());
        let label = usage::fill(&self.look.format, &[("usage", percent)]);
        let color = self.look.color_for(ctx.foreground, self.usage);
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

/// Lê `/proc/stat` a cada intervalo e manda a porcentagem entre duas leituras seguidas.
fn watch(interval: &Duration) -> impl Stream<Item = Option<u32>> + use<> {
    let interval = *interval;
    iced::stream::channel(1, async move |mut out: Sender<Option<u32>>| {
        let mut last_error = None;
        let mut previous = read(&mut last_error);
        let mut wait = FIRST_GAP;
        loop {
            tokio::time::sleep(wait).await;
            let now = read(&mut last_error);
            let percent = match (previous, now) {
                (Some(before), Some(after)) => Some(usage_between(before, after)),
                _ => None,
            };
            if out.send(percent).await.is_err() {
                return;
            }
            previous = now;
            wait = interval;
        }
    })
}

fn read(last_error: &mut Option<String>) -> Option<Ticks> {
    usage::read(PATH, WHAT, parse_stat, last_error)
}

/// Contadores acumulados desde o boot, em jiffies (centésimos de segundo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticks {
    /// Ocioso: `idle` + `iowait`.
    pub idle: u64,
    /// Soma de user, nice, system, idle, iowait, irq, softirq e steal.
    pub total: u64,
}

/// Interpreta a linha `cpu` (a do total, sem número de núcleo) de `/proc/stat`. Os campos
/// `guest` e `guest_nice` ficam de fora: o kernel já os soma em `user` e `nice`.
pub fn parse_stat(text: &str) -> Result<Ticks, String> {
    let line = text
        .lines()
        .find(|l| l.split_whitespace().next() == Some("cpu"))
        .ok_or_else(|| "linha cpu ausente em /proc/stat".to_string())?;
    let fields = line
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(|v| v.parse::<u64>().map_err(|_| format!("campo inválido em /proc/stat: {v}")))
        .collect::<Result<Vec<u64>, String>>()?;
    if fields.len() < 4 {
        return Err("linha cpu de /proc/stat curta demais".to_string());
    }
    let idle = fields[3] + fields.get(4).copied().unwrap_or(0);
    let total = fields.iter().sum();
    Ok(Ticks { idle, total })
}

/// Porcentagem de uso (inteira) entre duas leituras. Sem tempo decorrido (contador parado ou
/// andando para trás), dá 0 em vez de dividir por zero.
pub fn usage_between(before: Ticks, after: Ticks) -> u32 {
    let total = after.total.saturating_sub(before.total);
    if total == 0 {
        return 0;
    }
    let idle = after.idle.saturating_sub(before.idle).min(total);
    let busy = total - idle;
    ((busy * 100 + total / 2) / total) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_aggregate_line() {
        let stat = "cpu  4705 150 1120 16250 1140 0 80 0 0 0\ncpu0 1 0 1 1 0 0 0 0 0 0\nintr 1";
        assert_eq!(parse_stat(stat), Ok(Ticks { idle: 17390, total: 23445 }));
    }

    #[test]
    fn guest_fields_are_not_counted() {
        // guest (9º) e guest_nice (10º) já estão em user e nice: não podem entrar no total.
        let stat = "cpu 1 0 1 1 0 0 0 0 5 5\n";
        assert_eq!(parse_stat(stat), Ok(Ticks { idle: 1, total: 3 }));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_stat("cpu0 1 2 3 4\n").is_err(), "falta a linha agregada");
        assert!(parse_stat("cpu 1 2 3\n").is_err(), "poucos campos");
        assert!(parse_stat("cpu 1 x 3 4\n").is_err(), "campo que não é número");
    }

    #[test]
    fn usage_is_busy_share_between_reads() {
        let before = Ticks { idle: 100, total: 200 };
        // 100 ticks passaram, 50 deles ociosos: metade ocupada.
        assert_eq!(usage_between(before, Ticks { idle: 150, total: 300 }), 50);
        // Tudo ocioso: 0%. Tudo ocupado: 100%.
        assert_eq!(usage_between(before, Ticks { idle: 200, total: 300 }), 0);
        assert_eq!(usage_between(before, Ticks { idle: 100, total: 300 }), 100);
        // Arredonda para o inteiro mais próximo (2 de 3 ocupados = 67%).
        assert_eq!(usage_between(before, Ticks { idle: 101, total: 203 }), 67);
    }

    #[test]
    fn unchanged_counter_is_zero_percent() {
        let t = Ticks { idle: 100, total: 200 };
        assert_eq!(usage_between(t, t), 0, "contador parado não divide por zero");
        // Contador que voltou (reinício do kernel): também 0, sem estourar.
        assert_eq!(usage_between(t, Ticks { idle: 5, total: 10 }), 0);
    }
}
