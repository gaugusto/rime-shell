//! Brilho dos monitores por DDC/CI, numa thread só.
//!
//! Cada monitor tem o **seu** brilho. Um pedido tem um alvo ([`Target`]): o monitor com foco no
//! niri (padrão), uma saída pelo nome, ou todas. O passo (`+5`, `-5`) é aplicado a cada saída
//! alvo sobre o próprio valor, limitado a 0..100; o valor absoluto vai igual para as saídas alvo.
//! Saídas fora do alvo não são tocadas.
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

/// Alvo de um pedido de brilho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// O monitor com foco no niri (ou o primeiro, se o foco não for um monitor casado).
    Focused,
    /// Todos os monitores casados: o passo vale para cada um sobre o próprio valor.
    All,
    /// Um monitor pelo nome (ex.: `DP-2`).
    Output(String),
}

impl Target {
    /// Argumento do D-Bus: `""` é o foco, `"*"` todos, qualquer outro é o nome da saída.
    pub fn from_arg(arg: &str) -> Target {
        match arg.trim() {
            "" => Target::Focused,
            "*" => Target::All,
            name => Target::Output(name.to_string()),
        }
    }

    /// Forma de [`Target::from_arg`] (usada pelo cliente da CLI).
    pub fn to_arg(&self) -> String {
        match self {
            Target::Focused => String::new(),
            Target::All => "*".to_string(),
            Target::Output(name) => name.clone(),
        }
    }
}

/// Saídas que o pedido atinge, e um aviso se o foco não serviu (para o log, uma vez).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub outputs: Vec<String>,
    pub note: Option<String>,
}

/// Escolhe as saídas do pedido. Sem nenhum monitor lido, ou com um nome que não é um monitor
/// casado, é erro. Com foco desconhecido ou fora dos casados, usa o primeiro monitor.
pub fn choose(levels: &[Level], target: &Target, focused: Option<&str>) -> Result<Chosen, String> {
    let first = levels.first().ok_or("o brilho ainda não foi lido dos monitores")?;
    match target {
        Target::All => Ok(Chosen { outputs: levels.iter().map(|l| l.output.clone()).collect(), note: None }),
        Target::Output(name) => match levels.iter().find(|l| &l.output == name) {
            Some(l) => Ok(Chosen { outputs: vec![l.output.clone()], note: None }),
            None => Err(format!("{name} não é um monitor casado com DDC/CI")),
        },
        Target::Focused => match focused {
            Some(f) if levels.iter().any(|l| l.output == f) => {
                Ok(Chosen { outputs: vec![f.to_string()], note: None })
            }
            _ => {
                let note = match focused {
                    Some(f) => format!("{f} não é um monitor casado com DDC/CI; usando {}", first.output),
                    None => format!("foco do niri desconhecido; usando {}", first.output),
                };
                Ok(Chosen { outputs: vec![first.output.clone()], note: Some(note) })
            }
        },
    }
}

/// Saída cujo valor o OSD mostra e a `Brightness()` devolve: a do alvo (para `All`, a do foco).
pub fn place(levels: &[Level], target: &Target, focused: Option<&str>) -> Option<String> {
    match target {
        Target::Output(name) => Some(name.clone()),
        Target::Focused | Target::All => choose(levels, &Target::Focused, focused).ok()?.outputs.into_iter().next(),
    }
}

/// Brilho da saída de [`place`].
pub fn reading(levels: &[Level], target: &Target, focused: Option<&str>) -> Option<u32> {
    let output = place(levels, target, focused)?;
    levels.iter().find(|l| l.output == output).map(|l| l.percent)
}

/// Passo relativo nas saídas `outputs`: cada uma sobe ou desce `delta` sobre o próprio valor,
/// limitado a 0..100. As demais ficam como estão.
pub fn step_levels(levels: &[Level], outputs: &[String], delta: i32) -> Vec<Level> {
    levels
        .iter()
        .map(|l| {
            let percent = if outputs.contains(&l.output) { ddc::step_percent(l.percent, delta) } else { l.percent };
            Level { output: l.output.clone(), percent }
        })
        .collect()
}

/// Valor absoluto nas saídas `outputs` (limitado a 100). As demais ficam como estão.
pub fn set_levels(levels: &[Level], outputs: &[String], percent: u32) -> Vec<Level> {
    levels
        .iter()
        .map(|l| {
            let percent = if outputs.contains(&l.output) { percent.min(100) } else { l.percent };
            Level { output: l.output.clone(), percent }
        })
        .collect()
}

/// Alvos para o trabalhador: uma entrada por saída.
pub fn targets(levels: &[Level]) -> Targets {
    levels.iter().map(|l| (l.output.clone(), l.percent)).collect()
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

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn target_argument_round_trips() {
        assert_eq!(Target::from_arg(""), Target::Focused);
        assert_eq!(Target::from_arg("*"), Target::All);
        assert_eq!(Target::from_arg("DP-2"), Target::Output("DP-2".into()));
        for t in [Target::Focused, Target::All, Target::Output("DP-1".into())] {
            assert_eq!(Target::from_arg(&t.to_arg()), t);
        }
    }

    #[test]
    fn focused_target_uses_the_focused_output_only() {
        let c = choose(&pair(), &Target::Focused, Some("DP-2")).unwrap();
        assert_eq!(c, Chosen { outputs: names(&["DP-2"]), note: None });
    }

    #[test]
    fn unknown_or_unmatched_focus_falls_back_to_the_first_with_a_note() {
        let none = choose(&pair(), &Target::Focused, None).unwrap();
        assert_eq!(none.outputs, names(&["DP-1"]));
        assert!(none.note.unwrap().contains("desconhecido"));
        let other = choose(&pair(), &Target::Focused, Some("HDMI-A-1")).unwrap();
        assert_eq!(other.outputs, names(&["DP-1"]));
        assert!(other.note.unwrap().contains("HDMI-A-1"));
    }

    #[test]
    fn named_target_and_all() {
        assert_eq!(choose(&pair(), &Target::Output("DP-2".into()), Some("DP-1")).unwrap().outputs, names(&["DP-2"]));
        assert!(choose(&pair(), &Target::Output("HDMI-A-1".into()), None).is_err());
        assert_eq!(choose(&pair(), &Target::All, Some("DP-2")).unwrap().outputs, names(&["DP-1", "DP-2"]));
    }

    #[test]
    fn nothing_read_is_an_error_for_every_target() {
        for t in [Target::Focused, Target::All, Target::Output("DP-1".into())] {
            assert!(choose(&[], &t, Some("DP-1")).is_err());
        }
    }

    #[test]
    fn step_changes_only_the_chosen_outputs() {
        let focused = choose(&pair(), &Target::Focused, Some("DP-2")).unwrap().outputs;
        assert_eq!(step_levels(&pair(), &focused, 5), vec![level("DP-1", 100), level("DP-2", 55)]);
        assert_eq!(step_levels(&pair(), &focused, -5), vec![level("DP-1", 100), level("DP-2", 45)]);
        let all = choose(&pair(), &Target::All, None).unwrap().outputs;
        assert_eq!(step_levels(&pair(), &all, 5), vec![level("DP-1", 100), level("DP-2", 55)]);
        assert_eq!(step_levels(&pair(), &all, -5), vec![level("DP-1", 95), level("DP-2", 45)]);
        // Cada um para no seu limite.
        assert_eq!(step_levels(&[level("A", 98), level("B", 3)], &names(&["A", "B"]), 5), vec![level("A", 100), level("B", 8)]);
        assert_eq!(step_levels(&[level("A", 98), level("B", 3)], &names(&["A", "B"]), -5), vec![level("A", 93), level("B", 0)]);
    }

    #[test]
    fn absolute_value_changes_only_the_chosen_outputs() {
        assert_eq!(set_levels(&pair(), &names(&["DP-2"]), 40), vec![level("DP-1", 100), level("DP-2", 40)]);
        assert_eq!(set_levels(&pair(), &names(&["DP-1", "DP-2"]), 40), vec![level("DP-1", 40), level("DP-2", 40)]);
        assert_eq!(set_levels(&pair(), &names(&["DP-1"]), 150), vec![level("DP-1", 100), level("DP-2", 50)]);
    }

    #[test]
    fn place_and_reading_follow_the_target() {
        assert_eq!(place(&pair(), &Target::Output("DP-2".into()), Some("DP-1")), Some("DP-2".into()));
        assert_eq!(place(&pair(), &Target::Focused, Some("DP-2")), Some("DP-2".into()));
        assert_eq!(place(&pair(), &Target::All, Some("DP-2")), Some("DP-2".into()));
        assert_eq!(reading(&pair(), &Target::Focused, Some("DP-2")), Some(50));
        assert_eq!(reading(&pair(), &Target::Output("DP-1".into()), Some("DP-2")), Some(100));
        assert_eq!(reading(&pair(), &Target::All, None), Some(100), "sem foco: o primeiro");
        assert_eq!(reading(&[], &Target::All, None), None);
    }

    #[test]
    fn targets_keep_one_entry_per_output() {
        assert_eq!(targets(&pair()), vec![("DP-1".to_string(), 100), ("DP-2".to_string(), 50)]);
    }
}
