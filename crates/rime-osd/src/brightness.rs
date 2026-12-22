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
//!
//! Uma escrita que falha é repetida até [`WRITE_TRIES`] vezes, reabrindo o barramento antes de
//! cada nova tentativa. Se todas falham, o monitor **continua** na lista (o próximo pedido tenta
//! de novo) e a thread avisa o daemon com [`Event::Failed`], para ele desfazer o valor mostrado.
//! O aviso no log sai uma vez por sequência de falhas.
//!
//! O acesso ao hardware passa pelo trait [`Port`]: o real é [`Hardware`]; os testes usam um
//! falso, sem `/dev/i2c-*` e sem esperar de verdade.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::sleep;
use std::time::Duration;

use iced::futures::channel::mpsc::UnboundedSender;

use crate::config::Outputs;
use crate::ddc::{self, Bus, Vcp, DDC_ADDR, GAP, VCP_LUMINANCE};
use crate::monitors::Found;

/// Tentativas de escrita por pedido. A primeira usa o barramento aberto; as demais o reabrem.
pub const WRITE_TRIES: usize = 3;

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
    /// A escrita de `target` na saída `output` falhou em todas as tentativas. `actual` é o último
    /// valor que se sabe estar no monitor.
    Failed { output: String, target: u32, actual: u32 },
}

/// Acesso ao hardware usado pela thread: abrir o barramento, ler e escrever o brilho, e esperar.
/// O real é [`Hardware`]; os testes usam um falso.
pub trait Port {
    type Bus;
    fn open(&mut self, number: u32) -> Result<Self::Bus, String>;
    fn read(&mut self, bus: &mut Self::Bus) -> Result<Vcp, String>;
    fn write(&mut self, bus: &mut Self::Bus, raw: u16) -> Result<(), String>;
    fn wait(&mut self, time: Duration);
}

/// O hardware de verdade: `/dev/i2c-N` pelo DDC/CI de [`ddc`].
pub struct Hardware;

impl Port for Hardware {
    type Bus = Bus;

    fn open(&mut self, number: u32) -> Result<Bus, String> {
        Bus::open(number, DDC_ADDR).map_err(|e| format!("não abriu o barramento: {e}"))
    }

    fn read(&mut self, bus: &mut Bus) -> Result<Vcp, String> {
        bus.get_vcp(VCP_LUMINANCE)
    }

    fn write(&mut self, bus: &mut Bus, raw: u16) -> Result<(), String> {
        bus.set_vcp(VCP_LUMINANCE, raw)
    }

    fn wait(&mut self, time: Duration) {
        sleep(time)
    }
}

/// Monitor que respondeu à leitura inicial. `last` é o último valor que ficou no monitor.
struct Live<B> {
    output: String,
    /// Número do barramento (`/dev/i2c-N`), para reabrir.
    number: u32,
    /// Barramento aberto; `None` depois de uma reabertura que falhou (a próxima escrita reabre).
    bus: Option<B>,
    max: u16,
    last: u32,
    /// Uma sequência de falhas já foi para o log; não avisa de novo até voltar a funcionar.
    failing: bool,
}

/// Inicia a thread para `monitors` (saídas já casadas com o barramento). Devolve sem esperar.
pub fn start(monitors: Vec<Found>, events: UnboundedSender<Event>) {
    let (tx, rx) = mpsc::channel::<Targets>();
    if events.unbounded_send(Event::Target(tx)).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("rime-osd-brilho".into()).spawn(move || run(&mut Hardware, monitors, rx, events));
    if let Err(e) = spawned {
        eprintln!("rime-osd: não foi possível criar a thread do brilho: {e}");
    }
}

fn run<P: Port>(port: &mut P, monitors: Vec<Found>, targets: Receiver<Targets>, events: UnboundedSender<Event>) {
    let mut live: Vec<Live<P::Bus>> = Vec::new();
    for found in monitors {
        match open_and_read(port, &found) {
            Ok(m) => live.push(m),
            Err(e) => eprintln!("rime-osd: {} (i2c-{}) não respondeu ao DDC/CI: {e}; ignorado", found.output, found.bus),
        }
        port.wait(GAP);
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
        write_pending(port, &mut live, &pending, &events);
    }
}

/// Abre o barramento e lê o brilho de um monitor que pode responder.
fn open_and_read<P: Port>(port: &mut P, found: &Found) -> Result<Live<P::Bus>, String> {
    let mut bus = port.open(found.bus)?;
    let vcp = port.read(&mut bus)?;
    let percent = ddc::percent_of(vcp).ok_or("máximo do brilho é zero")?;
    Ok(Live { output: found.output.clone(), number: found.bus, bus: Some(bus), max: vcp.max, last: percent, failing: false })
}

/// Escreve os alvos pendentes, só nos monitores cujo alvo é diferente do último valor. Uma falha
/// total mantém o monitor na lista e manda [`Event::Failed`] ao daemon.
fn write_pending<P: Port>(port: &mut P, live: &mut [Live<P::Bus>], pending: &Targets, events: &UnboundedSender<Event>) {
    for m in live.iter_mut() {
        let Some(&(_, target)) = pending.iter().find(|(o, _)| *o == m.output) else { continue };
        if target == m.last {
            continue;
        }
        let raw = ddc::raw_for_percent(target, m.max);
        match write_with_retries(port, m, raw) {
            Ok(()) => {
                m.last = target;
                m.failing = false;
            }
            Err(e) => {
                if !m.failing {
                    eprintln!("rime-osd: {} não aceitou o brilho ({e}); tentando de novo no próximo pedido", m.output);
                    m.failing = true;
                }
                let _ = events.unbounded_send(Event::Failed { output: m.output.clone(), target, actual: m.last });
            }
        }
        port.wait(GAP);
    }
}

/// Escreve `raw` no monitor, até [`WRITE_TRIES`] vezes. A primeira tentativa usa o barramento
/// aberto; as seguintes fecham o descritor antigo e reabrem (uma reabertura que falha conta como
/// tentativa perdida). Devolve o erro da última tentativa.
fn write_with_retries<P: Port>(port: &mut P, m: &mut Live<P::Bus>, raw: u16) -> Result<(), String> {
    let mut last = String::from("nenhuma tentativa");
    for attempt in 0..WRITE_TRIES {
        if attempt > 0 {
            port.wait(GAP);
            m.bus = None;
        }
        if m.bus.is_none() {
            match port.open(m.number) {
                Ok(bus) => m.bus = Some(bus),
                Err(e) => {
                    last = e;
                    continue;
                }
            }
        }
        if let Some(bus) = m.bus.as_mut() {
            match port.write(bus, raw) {
                Ok(()) => return Ok(()),
                Err(e) => last = e,
            }
        }
    }
    Err(last)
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

/// Decisão do daemon ao receber [`Event::Failed`]: se a saída ainda está no alvo que falhou, volta
/// o nível para `actual` e devolve os novos níveis. Se já há um pedido mais novo para a saída
/// (o nível não é mais `target`), `None`: esse pedido não pode ser desfeito.
pub fn revert(levels: &[Level], output: &str, target: u32, actual: u32) -> Option<Vec<Level>> {
    let current = levels.iter().find(|l| l.output == output)?;
    (current.percent == target).then(|| set_levels(levels, &[output.to_string()], actual))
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

#[cfg(test)]
mod retry_tests {
    use std::collections::{HashMap, VecDeque};
    use std::time::Duration;

    use iced::futures::channel::mpsc::{unbounded, UnboundedReceiver};

    use super::*;

    /// Barramento falso: (número, identificador da abertura). A abertura feita no início tem
    /// identificador 0; cada reabertura usa o contador de aberturas, então a tentativa mostra
    /// qual descritor foi usado.
    type FakeBus = (u32, u32);

    /// Hardware falso: cada chamada consome o próximo resultado do roteiro; sem roteiro, dá certo.
    #[derive(Default)]
    struct FakePort {
        /// Quantas vezes `open` foi chamado (sucesso ou não).
        opens: u32,
        open_script: VecDeque<bool>,
        write_script: HashMap<u32, VecDeque<bool>>,
        /// Cada tentativa de escrita: (barramento usado, valor bruto).
        attempts: Vec<(FakeBus, u16)>,
        /// Escritas que deram certo: (número do barramento, valor bruto).
        writes: Vec<(u32, u16)>,
        waits: Vec<Duration>,
    }

    impl FakePort {
        fn fail_writes(&mut self, bus: u32, times: usize) {
            self.write_script.entry(bus).or_default().extend(std::iter::repeat_n(false, times));
        }

        fn fail_opens(&mut self, results: &[bool]) {
            self.open_script.extend(results.iter().copied());
        }
    }

    impl Port for FakePort {
        type Bus = FakeBus;

        fn open(&mut self, number: u32) -> Result<FakeBus, String> {
            self.opens += 1;
            if self.open_script.pop_front().unwrap_or(true) {
                Ok((number, self.opens))
            } else {
                Err("falso".into())
            }
        }

        fn read(&mut self, _bus: &mut FakeBus) -> Result<Vcp, String> {
            Ok(Vcp { current: 50, max: 100 })
        }

        fn write(&mut self, bus: &mut FakeBus, raw: u16) -> Result<(), String> {
            self.attempts.push((*bus, raw));
            if self.write_script.get_mut(&bus.0).and_then(|q| q.pop_front()).unwrap_or(true) {
                self.writes.push((bus.0, raw));
                Ok(())
            } else {
                Err("falso".into())
            }
        }

        fn wait(&mut self, time: Duration) {
            self.waits.push(time);
        }
    }

    fn live(output: &str, number: u32, last: u32) -> Live<FakeBus> {
        Live { output: output.into(), number, bus: Some((number, 0)), max: 100, last, failing: false }
    }

    fn pending(list: &[(&str, u32)]) -> Targets {
        list.iter().map(|(o, p)| (o.to_string(), *p)).collect()
    }

    fn drain(rx: &mut UnboundedReceiver<Event>) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            out.push(e);
        }
        out
    }

    fn failed(events: &[Event]) -> Vec<(String, u32, u32)> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Failed { output, target, actual } => Some((output.clone(), *target, *actual)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn transient_failure_recovers_on_the_retry_with_a_reopened_bus() {
        let mut port = FakePort::default();
        port.fail_writes(1, 1);
        let mut m = vec![live("DP-1", 1, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 40)]), &tx);

        // Primeira tentativa com o descritor antigo; a segunda reabre (identificador 1).
        assert_eq!(port.attempts, vec![((1, 0), 40), ((1, 1), 40)]);
        assert_eq!(port.writes, vec![(1, 40)]);
        assert_eq!(port.opens, 1);
        assert_eq!(m[0].last, 40);
        assert!(!m[0].failing);
        assert!(failed(&drain(&mut rx)).is_empty());
        assert_eq!(port.waits, vec![GAP, GAP], "espera entre a tentativa e a reabertura, e depois do monitor");
    }

    #[test]
    fn total_failure_keeps_the_monitor_and_reports_the_values() {
        let mut port = FakePort::default();
        port.fail_writes(1, 3);
        let mut m = vec![live("DP-1", 1, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 40)]), &tx);

        assert_eq!(port.attempts.len(), WRITE_TRIES);
        assert_eq!(port.opens, 2, "as tentativas 2 e 3 reabrem o barramento");
        assert_eq!(m.len(), 1, "o monitor continua na lista");
        assert_eq!(m[0].last, 50, "o último valor que ficou no monitor não muda");
        assert!(m[0].failing);
        assert_eq!(failed(&drain(&mut rx)), vec![("DP-1".to_string(), 40, 50)]);

        // O pedido seguinte volta a escrever (e a sequência de falhas acabou).
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 45)]), &tx);
        assert_eq!(port.writes, vec![(1, 45)]);
        assert_eq!(m[0].last, 45);
        assert!(!m[0].failing);
        assert!(failed(&drain(&mut rx)).is_empty());
    }

    #[test]
    fn repeated_failures_keep_the_failing_flag_for_the_log() {
        let mut port = FakePort::default();
        port.fail_writes(1, 6);
        let mut m = vec![live("DP-1", 1, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 40)]), &tx);
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 30)]), &tx);
        // Cada pedido manda o seu Failed; o aviso no log é controlado pelo `failing` (já ligado).
        assert_eq!(failed(&drain(&mut rx)), vec![("DP-1".to_string(), 40, 50), ("DP-1".to_string(), 30, 50)]);
        assert!(m[0].failing);
    }

    #[test]
    fn failure_of_one_monitor_does_not_touch_the_other() {
        let mut port = FakePort::default();
        port.fail_writes(1, 3);
        let mut m = vec![live("DP-1", 1, 50), live("DP-2", 2, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 40), ("DP-2", 30)]), &tx);

        assert_eq!(port.writes, vec![(2, 30)]);
        assert_eq!(m[0].last, 50);
        assert_eq!(m[1].last, 30);
        assert!(!m[1].failing);
        assert_eq!(failed(&drain(&mut rx)), vec![("DP-1".to_string(), 40, 50)]);
    }

    #[test]
    fn a_reopen_that_fails_counts_as_an_attempt() {
        let mut port = FakePort::default();
        port.fail_writes(1, 1);
        port.fail_opens(&[false, true]);
        let mut m = vec![live("DP-1", 1, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 40)]), &tx);

        // Tentativa 1 falha na escrita; tentativa 2 não reabre; tentativa 3 reabre e escreve.
        assert_eq!(port.attempts, vec![((1, 0), 40), ((1, 2), 40)]);
        assert_eq!(m[0].last, 40);
        assert!(failed(&drain(&mut rx)).is_empty());
    }

    #[test]
    fn when_every_reopen_fails_the_next_request_opens_again() {
        let mut port = FakePort::default();
        port.fail_writes(1, 1);
        port.fail_opens(&[false, false]);
        let mut m = vec![live("DP-1", 1, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 40)]), &tx);

        assert_eq!(port.attempts, vec![((1, 0), 40)], "sem barramento não há escrita");
        assert!(m[0].bus.is_none());
        assert_eq!(failed(&drain(&mut rx)), vec![("DP-1".to_string(), 40, 50)]);

        // O próximo pedido abre o barramento de novo (a abertura agora funciona).
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 45)]), &tx);
        assert_eq!(port.attempts.last(), Some(&((1, 3), 45)));
        assert_eq!(m[0].last, 45);
        assert!(m[0].bus.is_some());
    }

    #[test]
    fn same_target_is_not_written() {
        let mut port = FakePort::default();
        let mut m = vec![live("DP-1", 1, 50)];
        let (tx, mut rx) = unbounded();
        write_pending(&mut port, &mut m, &pending(&[("DP-1", 50)]), &tx);
        assert!(port.attempts.is_empty());
        assert!(port.waits.is_empty());
        assert!(drain(&mut rx).is_empty());
    }

    #[test]
    fn monitor_that_does_not_answer_at_start_is_left_out() {
        let mut port = FakePort::default();
        port.fail_opens(&[false]);
        let (target_tx, target_rx) = mpsc::channel::<Targets>();
        drop(target_tx);
        let (tx, mut rx) = unbounded();
        let monitors = vec![Found { output: "DP-1".into(), bus: 1 }, Found { output: "DP-2".into(), bus: 2 }];
        run(&mut port, monitors, target_rx, tx);
        match drain(&mut rx).first() {
            Some(Event::Read(levels)) => assert_eq!(levels, &vec![Level { output: "DP-2".into(), percent: 50 }]),
            other => panic!("esperava Read, veio {other:?}"),
        }
    }

    #[test]
    fn queued_requests_keep_only_the_newest_target_per_monitor() {
        let mut port = FakePort::default();
        let (target_tx, target_rx) = mpsc::channel::<Targets>();
        target_tx.send(pending(&[("DP-1", 20)])).unwrap();
        target_tx.send(pending(&[("DP-1", 30), ("DP-2", 60)])).unwrap();
        target_tx.send(pending(&[("DP-1", 40)])).unwrap();
        drop(target_tx);
        let (tx, _rx) = unbounded();
        let monitors = vec![Found { output: "DP-1".into(), bus: 1 }, Found { output: "DP-2".into(), bus: 2 }];
        run(&mut port, monitors, target_rx, tx);
        assert_eq!(port.writes, vec![(1, 40), (2, 60)]);
    }

    #[test]
    fn revert_only_when_the_failed_target_is_still_current() {
        let levels = vec![Level { output: "DP-1".into(), percent: 40 }, Level { output: "DP-2".into(), percent: 60 }];
        // O alvo que falhou ainda é o atual: volta para o valor que está no monitor.
        assert_eq!(
            revert(&levels, "DP-1", 40, 50),
            Some(vec![Level { output: "DP-1".into(), percent: 50 }, Level { output: "DP-2".into(), percent: 60 }])
        );
        // Já há um pedido mais novo (40 não é mais o atual): não desfaz.
        assert_eq!(revert(&levels, "DP-1", 30, 50), None);
        // Saída que não existe: nada a fazer.
        assert_eq!(revert(&levels, "HDMI-A-1", 40, 50), None);
    }
}
