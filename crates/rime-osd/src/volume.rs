//! Volume e mudo da saída padrão, pela libpulse (PulseAudio ou pipewire-pulse).
//!
//! Mesmo desenho do módulo de áudio da rime-bar, sem polling: uma thread dona da conexão
//! (mainloop com thread própria) assina os eventos de sink e de servidor e manda o estado do
//! sink padrão só quando algo muda. Se o servidor não existir ou cair, a thread tenta de novo a
//! cada poucos segundos e avisa com [`Event::Offline`].
//!
//! Duplicado de propósito: a rime-bar tem o observador acoplado aos seus módulos iced. Se um
//! terceiro programa precisar dele, extraia para o rime-core (feature `pulse`).
//!
//! Quando mostrar o OSD: [`changed`] decide. Só quando o sink padrão é o mesmo de antes e o
//! volume ou o mudo mudou. Na conexão inicial, numa reconexão e quando a saída padrão troca, o
//! estado é guardado sem OSD.

use std::sync::mpsc::{self, Receiver};
use std::thread::sleep;
use std::time::Duration;

use iced::futures::channel::mpsc::UnboundedSender;
use libpulse_binding::callbacks::ListResult;
use libpulse_binding::context::subscribe::InterestMaskSet;
use libpulse_binding::context::{Context, FlagSet, State};
use libpulse_binding::mainloop::threaded::Mainloop;

/// Intervalo entre tentativas de conexão com o servidor.
const RETRY: Duration = Duration::from_secs(3);
/// `PA_VOLUME_NORM`: 65536 é 100%.
const NORM: u64 = 65536;

/// O que a thread manda para o daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Estado do sink padrão (volume médio em %, pode passar de 100, e mudo).
    Sink(Sink),
    /// Sem servidor de áudio (ou a conexão caiu).
    Offline,
}

/// Cópia do sink padrão: nome, volume médio e mudo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sink {
    pub name: String,
    pub percent: u32,
    pub muted: bool,
}

/// Ícone do volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Muted,
    Low,
    Medium,
    High,
}

/// Entradas da thread: avisos das callbacks da libpulse.
#[derive(Debug, Clone)]
enum Input {
    /// Algo mudou no servidor (sink ou servidor): perguntar de novo.
    Changed,
    /// Nome da saída padrão, respondido pelo servidor.
    Default(String),
    /// Estado lido da saída padrão.
    Sink(Sink),
    /// Mudou o estado da conexão.
    State,
}

/// Roda para sempre: conecta, atende até a conexão cair e tenta de novo. Sai quando o daemon
/// deixa de ouvir (o canal fecha).
pub fn run(out: UnboundedSender<Event>) {
    let mut reported: Option<String> = None;
    loop {
        if out.is_closed() {
            return;
        }
        match session(&out) {
            Ok(()) => return,
            Err(e) => {
                if reported.as_deref() != Some(e.as_str()) {
                    eprintln!("rime-osd: volume: {e}; tentando de novo…");
                    reported = Some(e);
                }
            }
        }
        if out.unbounded_send(Event::Offline).is_err() {
            return;
        }
        sleep(RETRY);
    }
}

/// Uma conexão completa. `Ok(())` = o daemon parou de ouvir; `Err` = sem servidor ou conexão
/// perdida.
fn session(out: &UnboundedSender<Event>) -> Result<(), String> {
    let mut ml = Mainloop::new().ok_or("não foi possível criar o mainloop da libpulse")?;
    let mut ctx = Context::new(&ml, crate::PROGRAM).ok_or("não foi possível criar o contexto da libpulse")?;
    ml.start().map_err(|e| format!("mainloop da libpulse: {e}"))?;
    let (tx, rx) = mpsc::channel::<Input>();
    let result = serve(out, &tx, &rx, &mut ml, &mut ctx);
    // Desmonta antes de soltar o contexto e o mainloop (nessa ordem).
    ml.lock();
    ctx.set_state_callback(None);
    ctx.set_subscribe_callback(None);
    ctx.disconnect();
    ml.unlock();
    ml.stop();
    result
}

fn serve(
    out: &UnboundedSender<Event>,
    tx: &mpsc::Sender<Input>,
    rx: &Receiver<Input>,
    ml: &mut Mainloop,
    ctx: &mut Context,
) -> Result<(), String> {
    let state_tx = tx.clone();
    ml.lock();
    ctx.set_state_callback(Some(Box::new(move || {
        let _ = state_tx.send(Input::State);
    })));
    let started = ctx.connect(None, FlagSet::NOAUTOSPAWN, None);
    ml.unlock();
    started.map_err(|e| format!("servidor de áudio indisponível: {e}"))?;

    // Espera ficar pronto; cada mudança de estado acorda a espera.
    loop {
        ml.lock();
        let state = ctx.get_state();
        ml.unlock();
        match state {
            State::Ready => break,
            State::Failed | State::Terminated => return Err("servidor de áudio indisponível".into()),
            _ => {}
        }
        if rx.recv().is_err() {
            return Ok(());
        }
    }

    let introspect = {
        ml.lock();
        let introspect = ctx.introspect();
        let events_tx = tx.clone();
        ctx.set_subscribe_callback(Some(Box::new(move |_, _, _| {
            let _ = events_tx.send(Input::Changed);
        })));
        let _ = ctx.subscribe(InterestMaskSet::SINK | InterestMaskSet::SERVER, |_| {});
        let _ = tx.send(Input::Changed); // estado inicial
        ml.unlock();
        introspect
    };

    loop {
        let Ok(input) = rx.recv() else { return Ok(()) };
        match input {
            Input::Changed => {
                ml.lock();
                let t = tx.clone();
                let _ = introspect.get_server_info(move |info| {
                    if let Some(name) = info.default_sink_name.as_deref() {
                        let _ = t.send(Input::Default(name.to_string()));
                    }
                });
                ml.unlock();
            }
            Input::Default(name) => {
                ml.lock();
                let t = tx.clone();
                let _ = introspect.get_sink_info_by_name(&name, move |result| {
                    if let ListResult::Item(info) = result {
                        let sink = Sink {
                            name: info.name.as_deref().unwrap_or_default().to_string(),
                            percent: percent_of(&info.volume.get().iter().map(|v| v.0).collect::<Vec<_>>()),
                            muted: info.mute,
                        };
                        let _ = t.send(Input::Sink(sink));
                    }
                });
                ml.unlock();
            }
            Input::Sink(sink) => {
                if out.unbounded_send(Event::Sink(sink)).is_err() {
                    return Ok(());
                }
            }
            Input::State => {
                ml.lock();
                let state = ctx.get_state();
                ml.unlock();
                if matches!(state, State::Failed | State::Terminated) {
                    return Err("servidor de áudio desconectou".into());
                }
            }
        }
    }
}

/// Volume médio dos canais, em porcentagem (arredondado; pode passar de 100).
pub fn percent_of(channels: &[u32]) -> u32 {
    if channels.is_empty() {
        return 0;
    }
    let sum: u64 = channels.iter().map(|&v| v as u64).sum();
    let average = sum / channels.len() as u64;
    ((average * 100 + NORM / 2) / NORM) as u32
}

/// Ícone para o volume: mudo (ou volume 0) é o riscado; depois baixo (até 33%), médio (até
/// 66%) e alto.
pub fn icon_for(percent: u32, muted: bool) -> Icon {
    if muted || percent == 0 {
        Icon::Muted
    } else if percent <= 33 {
        Icon::Low
    } else if percent <= 66 {
        Icon::Medium
    } else {
        Icon::High
    }
}

/// Guarda o sink novo e diz se o OSD deve aparecer: só se é o mesmo sink de antes e o volume
/// ou o mudo mudou.
pub fn changed(last: &mut Option<Sink>, now: Sink) -> bool {
    let show = match last.as_ref() {
        Some(prev) => prev.name == now.name && (prev.percent != now.percent || prev.muted != now.muted),
        None => false,
    };
    *last = Some(now);
    show
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sink(name: &str, percent: u32, muted: bool) -> Sink {
        Sink { name: name.into(), percent, muted }
    }

    #[test]
    fn percent_is_the_rounded_average() {
        assert_eq!(percent_of(&[]), 0);
        assert_eq!(percent_of(&[NORM as u32]), 100);
        assert_eq!(percent_of(&[NORM as u32, NORM as u32 / 2]), 75);
        assert_eq!(percent_of(&[(NORM * 3 / 2) as u32]), 150, "acima de 100% também");
        assert_eq!(percent_of(&[NORM as u32 / 3]), 33);
    }

    #[test]
    fn icon_follows_level_and_mute() {
        assert_eq!(icon_for(50, true), Icon::Muted);
        assert_eq!(icon_for(0, false), Icon::Muted);
        assert_eq!(icon_for(33, false), Icon::Low);
        assert_eq!(icon_for(34, false), Icon::Medium);
        assert_eq!(icon_for(67, false), Icon::High);
        assert_eq!(icon_for(150, false), Icon::High);
    }

    #[test]
    fn first_state_and_sink_switch_do_not_show() {
        let mut last = None;
        assert!(!changed(&mut last, sink("a", 40, false)), "conexão inicial");
        assert!(!changed(&mut last, sink("b", 40, false)), "trocou a saída padrão");
        assert!(!changed(&mut last, sink("b", 40, false)), "sem mudança");
    }

    #[test]
    fn volume_or_mute_change_on_the_same_sink_shows() {
        let mut last = Some(sink("a", 40, false));
        assert!(changed(&mut last, sink("a", 45, false)));
        assert!(changed(&mut last, sink("a", 45, true)), "mudo");
        assert!(changed(&mut last, sink("a", 45, false)), "desmudo");
        assert!(!changed(&mut last, sink("a", 45, false)), "igual ao anterior");
    }
}
