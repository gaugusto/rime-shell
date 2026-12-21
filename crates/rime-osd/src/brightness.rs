//! Brilho dos monitores por DDC/CI, numa thread só.
//!
//! Cada monitor tem o **seu** brilho: o passo (`+5`, `-5`) é aplicado a cada um sobre o próprio
//! valor, limitado a 0..100, e o valor absoluto (`SetBrightness`) vai igual para todos. O que o
//! OSD mostra e o que `Brightness()` devolve é o valor do monitor com foco (ou o do primeiro
//! monitor configurado, se o foco não for um deles).
//!
//! A thread lê o brilho de cada monitor ao começar (e avisa, sem atrasar o daemon) e depois
//! espera **alvos** por saída. Apertos rápidos se acumulam no canal: quando a thread acorda,
//! junta os pedidos e fica só com o alvo mais novo de cada monitor, escrevendo com [`GAP`] entre
//! os comandos. Monitor que não responde ao DDC/CI é avisado uma vez e deixado de lado.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::sleep;

use iced::futures::channel::mpsc::UnboundedSender;

use crate::config::Outputs;
use crate::ddc::{self, Bus, DDC_ADDR, GAP, VCP_LUMINANCE};
use crate::monitors::Found;

/// Brilho de uma saída, em porcentagem (0 a 100).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    pub output: String,
    pub percent: u32,
}

/// Alvos por saída, enviados ao trabalhador. Cada entrada é (saída, porcentagem).
pub type Targets = Vec<(String, u32)>;

/// O que a thread manda para o daemon.
#[derive(Debug, Clone)]
pub enum Event {
    /// Canal para pedir alvos (enviado uma vez, antes da leitura inicial).
    Target(Sender<Targets>),
    /// Brilho lido de cada monitor que respondeu; vazio = nenhum respondeu.
    Read(Vec<Level>),
}

/// Monitor que respondeu à leitura inicial. `last` é o último valor que ficou no monitor.
struct Live {
    output: String,
    bus: Bus,
    max: u16,
    last: u32,
}

/// Inicia a thread para `monitors` (saídas já casadas com o barramento). Devolve sem esperar.
pub fn start(monitors: Vec<Found>, events: UnboundedSender<Event>) {
    let (tx, rx) = mpsc::channel::<Targets>();
    if events.unbounded_send(Event::Target(tx)).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("rime-osd-brilho".into()).spawn(move || run(monitors, rx, events));
    if let Err(e) = spawned {
        eprintln!("rime-osd: não foi possível criar a thread do brilho: {e}");
    }
}

fn run(monitors: Vec<Found>, targets: Receiver<Targets>, events: UnboundedSender<Event>) {
    let mut live: Vec<Live> = Vec::new();
    for found in monitors {
        match read_one(&found) {
            Ok((bus, percent, max)) => live.push(Live { output: found.output, bus, max, last: percent }),
            Err(e) => eprintln!("rime-osd: {} (i2c-{}) não respondeu ao DDC/CI: {e}; ignorado", found.output, found.bus),
        }
        sleep(GAP);
    }
    let levels = live.iter().map(|m| Level { output: m.output.clone(), percent: m.last }).collect();
    if events.unbounded_send(Event::Read(levels)).is_err() {
        return;
    }

    // Junta os pedidos acumulados: para cada saída, vale o alvo mais novo.
    while let Ok(mut pending) = targets.recv() {
        while let Ok(more) = targets.try_recv() {
            for (output, percent) in more {
                match pending.iter_mut().find(|(o, _)| *o == output) {
                    Some(entry) => entry.1 = percent,
                    None => pending.push((output, percent)),
                }
            }
        }
        live.retain_mut(|m| {
            let Some(&(_, target)) = pending.iter().find(|(o, _)| *o == m.output) else { return true };
            if target == m.last {
                return true;
            }
            let raw = ddc::raw_for_percent(target, m.max);
            let ok = match m.bus.set_vcp(VCP_LUMINANCE, raw) {
                Ok(()) => {
                    m.last = target;
                    true
                }
                Err(e) => {
                    eprintln!("rime-osd: {} não aceitou o brilho ({e}); ignorado", m.output);
                    false
                }
            };
            sleep(GAP);
            ok
        });
    }
}

/// Abre o barramento e lê o brilho. Devolve o barramento aberto, a porcentagem e o máximo.
fn read_one(found: &Found) -> Result<(Bus, u32, u16), String> {
    let mut bus = Bus::open(found.bus, DDC_ADDR).map_err(|e| format!("não abriu o barramento: {e}"))?;
    let vcp = bus.get_vcp(VCP_LUMINANCE)?;
    let percent = ddc::percent_of(vcp).ok_or("máximo do brilho é zero")?;
    Ok((bus, percent, vcp.max))
}

/// Quais dos monitores casados recebem o brilho, conforme `[brightness] outputs`. Devolve os
/// escolhidos e os nomes pedidos que não têm barramento DDC/CI (para avisar).
pub fn select(outputs: &Outputs, found: &[Found]) -> (Vec<Found>, Vec<String>) {
    match outputs {
        Outputs::All => (found.to_vec(), Vec::new()),
        Outputs::None => (Vec::new(), Vec::new()),
        Outputs::List(names) => {
            let chosen = found.iter().filter(|f| names.contains(&f.output)).cloned().collect();
            let missing = names.iter().filter(|n| !found.iter().any(|f| &f.output == *n)).cloned().collect();
            (chosen, missing)
        }
    }
}

/// Passo relativo: cada saída sobe ou desce `delta` sobre o próprio valor, limitado a 0..100.
pub fn step_levels(levels: &[Level], delta: i32) -> Vec<Level> {
    levels
        .iter()
        .map(|l| Level { output: l.output.clone(), percent: ddc::step_percent(l.percent, delta) })
        .collect()
}

/// Valor absoluto igual para todas as saídas (já limitado a 100 por quem chama).
pub fn set_all(levels: &[Level], percent: u32) -> Vec<Level> {
    levels.iter().map(|l| Level { output: l.output.clone(), percent: percent.min(100) }).collect()
}

/// Alvos para o trabalhador: uma entrada por saída.
pub fn targets(levels: &[Level]) -> Targets {
    levels.iter().map(|l| (l.output.clone(), l.percent)).collect()
}

/// Valor mostrado no OSD e devolvido por `Brightness()`: o da saída com foco, ou o da primeira
/// se o foco não for uma delas. `None` sem nenhuma saída.
pub fn display_value(levels: &[Level], focused: Option<&str>) -> Option<u32> {
    let by_focus = focused.and_then(|f| levels.iter().find(|l| l.output == f));
    by_focus.or(levels.first()).map(|l| l.percent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(output: &str, percent: u32) -> Level {
        Level { output: output.into(), percent }
    }

    fn pair() -> Vec<Level> {
        vec![level("DP-1", 100), level("DP-2", 50)]
    }

    #[test]
    fn step_is_applied_to_each_monitor_on_its_own_value() {
        assert_eq!(step_levels(&pair(), 5), vec![level("DP-1", 100), level("DP-2", 55)]);
        assert_eq!(step_levels(&pair(), -5), vec![level("DP-1", 95), level("DP-2", 45)]);
        // Cada um para no seu limite: 98 sobe até 100, 3 desce até 0.
        assert_eq!(step_levels(&[level("A", 98), level("B", 3)], 5), vec![level("A", 100), level("B", 8)]);
        assert_eq!(step_levels(&[level("A", 98), level("B", 3)], -5), vec![level("A", 93), level("B", 0)]);
    }

    #[test]
    fn absolute_value_is_the_same_for_all() {
        assert_eq!(set_all(&pair(), 40), vec![level("DP-1", 40), level("DP-2", 40)]);
        assert_eq!(set_all(&pair(), 150), vec![level("DP-1", 100), level("DP-2", 100)]);
    }

    #[test]
    fn display_is_the_focused_output_or_the_first() {
        assert_eq!(display_value(&pair(), Some("DP-2")), Some(50));
        assert_eq!(display_value(&pair(), Some("DP-1")), Some(100));
        assert_eq!(display_value(&pair(), Some("HDMI-A-1")), Some(100), "foco fora: o primeiro");
        assert_eq!(display_value(&pair(), None), Some(100));
        assert_eq!(display_value(&[], Some("DP-1")), None);
    }

    #[test]
    fn targets_keep_one_entry_per_output() {
        assert_eq!(targets(&pair()), vec![("DP-1".to_string(), 100), ("DP-2".to_string(), 50)]);
    }

    #[test]
    fn select_follows_the_outputs_option() {
        let found = vec![Found { output: "DP-1".into(), bus: 2 }, Found { output: "DP-2".into(), bus: 3 }];
        assert_eq!(select(&Outputs::All, &found).0.len(), 2);
        assert!(select(&Outputs::None, &found).0.is_empty());
        let (chosen, missing) = select(&Outputs::List(vec!["DP-2".into(), "HDMI-A-1".into()]), &found);
        assert_eq!(chosen, vec![Found { output: "DP-2".into(), bus: 3 }]);
        assert_eq!(missing, vec!["HDMI-A-1".to_string()]);
    }
}
