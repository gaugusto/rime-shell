//! Horário do painel "hoje" e a assinatura que avisa a virada do minuto (ou do segundo).
//! A conta de quanto falta para a próxima virada fica em funções puras, com testes. A regra é
//! a mesma do relógio da rime-bar: acorda só nas viradas, sem polling.

use std::time::Duration;

use chrono::format::{Item, Numeric, StrftimeItems};
use chrono::{Local, NaiveTime, Timelike};
use iced::futures::{channel::mpsc::Sender, SinkExt, Stream};

/// Com que frequência o aviso chega: a cada segundo (formato com segundos) ou a cada minuto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precision {
    Second,
    Minute,
}

impl Precision {
    /// Segundo se o formato do horário mostra segundos; minuto no resto (inclusive sem horário,
    /// porque a data também muda à meia-noite e o aviso por minuto basta para vê-la).
    pub fn for_format(format: Option<&str>) -> Self {
        match format {
            Some(f) if has_seconds(f) => Self::Second,
            _ => Self::Minute,
        }
    }
}

/// `true` se o formato mostra segundos (`%S`, `%T`, `%X`, `%r`, `%c`, `%+`, nanos ou timestamp).
pub fn has_seconds(format: &str) -> bool {
    StrftimeItems::new(format).any(|item| {
        matches!(
            item,
            Item::Numeric(Numeric::Second | Numeric::Timestamp, _) | Item::Fixed(chrono::format::Fixed::Nanosecond)
        )
    }) || ["%T", "%X", "%r", "%c", "%+"].iter().any(|s| format.contains(s))
}

/// Formato inválido faria o chrono entrar em pânico na hora de desenhar; aqui vira aviso.
pub fn validate(format: &str) -> Result<(), String> {
    if StrftimeItems::new(format).any(|item| matches!(item, Item::Error)) {
        Err(format!("formato de horário inválido: {format:?}"))
    } else {
        Ok(())
    }
}

/// Tempo até a próxima virada a partir de `now`: do início do próximo segundo (ou do próximo
/// minuto, com `Precision::Minute`).
pub fn until_next_tick(now: NaiveTime, precision: Precision) -> Duration {
    let into_second = Duration::from_nanos(now.nanosecond() as u64 % 1_000_000_000);
    let mut wait = Duration::from_secs(1).saturating_sub(into_second);
    if precision == Precision::Minute {
        wait += Duration::from_secs(59 - now.second().min(59) as u64);
    }
    wait
}

/// Um tique no começo de cada segundo ou minuto (alinhado ao relógio, não ao início do programa).
/// Usado com `Subscription::run_with`; o tique chega como `()`.
pub fn ticks(precision: &Precision) -> impl Stream<Item = ()> + use<> {
    let precision = *precision;
    iced::stream::channel(1, async move |mut out: Sender<()>| {
        loop {
            let wait = until_next_tick(Local::now().time(), precision);
            // Um pouco depois da virada, para nunca mostrar o segundo ou minuto anterior.
            tokio::time::sleep(wait + Duration::from_millis(5)).await;
            if out.send(()).await.is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u32, m: u32, s: u32, nanos: u32) -> NaiveTime {
        NaiveTime::from_hms_nano_opt(h, m, s, nanos).unwrap()
    }

    #[test]
    fn formats_with_seconds() {
        assert!(has_seconds("%H:%M:%S"));
        assert!(has_seconds("%T"));
        assert!(has_seconds("%X"));
        assert!(!has_seconds("%H:%M"));
        assert!(!has_seconds("%a %d %b  %H:%M"));
        assert_eq!(Precision::for_format(Some("%H:%M")), Precision::Minute);
        assert_eq!(Precision::for_format(Some("%T")), Precision::Second);
        assert_eq!(Precision::for_format(None), Precision::Minute);
    }

    #[test]
    fn invalid_format_is_rejected() {
        assert!(validate("%H:%M").is_ok());
        assert!(validate("%Q").is_err());
    }

    #[test]
    fn second_precision_waits_until_next_second() {
        assert_eq!(until_next_tick(at(10, 20, 30, 250_000_000), Precision::Second), Duration::from_millis(750));
        // Exatamente na virada: espera um segundo inteiro, não zero.
        assert_eq!(until_next_tick(at(10, 20, 30, 0), Precision::Second), Duration::from_secs(1));
    }

    #[test]
    fn minute_precision_waits_until_next_minute() {
        // 10:20:30,250: faltam 29,75 s para 10:21:00.
        assert_eq!(
            until_next_tick(at(10, 20, 30, 250_000_000), Precision::Minute),
            Duration::from_millis(29_750)
        );
        assert_eq!(until_next_tick(at(10, 20, 59, 999_000_000), Precision::Minute), Duration::from_millis(1));
        assert_eq!(until_next_tick(at(10, 20, 0, 0), Precision::Minute), Duration::from_secs(60));
    }

    #[test]
    fn leap_second_does_not_overflow() {
        // Segundo bissexto é representado com nanos >= 1e9; a conta não pode estourar.
        let wait = until_next_tick(at(23, 59, 59, 1_000_000_000 + 500_000_000), Precision::Minute);
        assert!(wait <= Duration::from_secs(1));
    }
}
