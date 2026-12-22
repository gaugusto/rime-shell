//! Áudio: volume e mudo da saída padrão (o sink padrão do PulseAudio ou do pipewire-pulse).
//!
//! Rolar o mouse sobre o módulo muda o volume (`step` por linha de rolagem); clique esquerdo
//! alterna o mudo; clique direito roda `right-click` (padrão `pavucontrol`), desanexado.
//!
//! Sem polling: uma thread dona da conexão com a libpulse (mainloop com thread própria) assina
//! os eventos de sink e de servidor (troca de saída padrão, volume ou mudo mudados por outro
//! programa) e avisa a barra só quando algo muda. Se o servidor cair ou ainda não existir, a
//! thread tenta de novo a cada poucos segundos, sem encher o stderr; enquanto isso o módulo
//! mostra o ícone riscado com `offline-foreground`. Ações (volume, mudo) vão pelo mesmo canal
//! para essa thread, que usa a mesma conexão: nada de abrir conexão a cada clique.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::{unbounded, UnboundedSender};
use iced::futures::Stream;
use iced::widget::{mouse_area, row, svg, text};
use iced::{mouse, Color, Element, Subscription, Task};
use libpulse_binding::callbacks::ListResult;
use libpulse_binding::context::introspect::Introspector;
use libpulse_binding::context::subscribe::InterestMaskSet;
use libpulse_binding::context::{Context, FlagSet, State};
use libpulse_binding::mainloop::threaded::Mainloop;
use libpulse_binding::volume::{ChannelVolumes, Volume};
use rime_core::reader::Reader;

use super::{Common, Context as BarContext};

pub const KEYS: &[&str] =
    &[
        "format",
        "step",
        "max-volume",
        "icon-size",
        "show-icon",
        "icon-color",
        "icon-position",
        "show-text",
        "spacing",
        "muted-foreground",
        "offline-foreground",
        "right-click",
    ];

const DEFAULT_FORMAT: &str = "{volume}%";

/// Alto-falante com as ondas conforme o nível (uma, duas ou três).
const LOW: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M15 9.2a4 4 0 0 1 0 5.6" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const MEDIUM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M15 9.2a4 4 0 0 1 0 5.6M17.8 6.8a7.5 7.5 0 0 1 0 10.4" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
const HIGH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M15 9.2a4 4 0 0 1 0 5.6M17.8 6.8a7.5 7.5 0 0 1 0 10.4M20.5 4.5a11 11 0 0 1 0 15" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;
/// Alto-falante riscado (mudo, volume 0 ou sem servidor): o traço tem um vão em volta.
const MUTED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="m"><rect width="24" height="24" fill="white"/><path d="M3 3L21 21" stroke="black" stroke-width="4.5"/></mask></defs><path mask="url(#m)" d="M3 9h3.8L12 5v14l-5.2-4H3z"/><path d="M3.5 3.5L20.5 20.5" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#;

/// Intervalo entre tentativas de conexão com o servidor.
const RETRY: Duration = Duration::from_secs(3);
/// `PA_VOLUME_NORM`: 65536 é 100%.
const NORM: u64 = 65536;
/// `PA_VOLUME_MAX`: teto que o servidor aceita.
const PA_MAX: u64 = u32::MAX as u64 / 2;
/// Rolagem do touchpad vem em pixels; uma linha equivale a este tanto.
const PIXELS_PER_LINE: f32 = 40.0;

#[derive(Debug, Clone)]
pub enum Message {
    /// Vem da thread da libpulse (conexão, estado).
    Bus(Event),
    /// Rolagem, em linhas (positivo = para cima = mais volume).
    Scroll(f32),
    ToggleMute,
    /// Clique direito: roda o comando `right-click`.
    Launch,
}

/// O que a thread da libpulse manda para a barra.
#[derive(Debug, Clone)]
pub enum Event {
    /// Canal para pedir ações à thread (enviado uma vez, ao iniciar).
    Handle(Sender<Input>),
    /// Estado da saída padrão; `None` = sem servidor de áudio.
    Status(Option<Level>),
}

/// Volume da saída padrão: média dos canais (em %, pode passar de 100) e mudo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub percent: u32,
    pub muted: bool,
}

/// Ícone escolhido para o nível atual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Muted,
    Low,
    Medium,
    High,
}

/// Ação pedida pela barra, executada pela thread da libpulse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Muda o volume em `delta` porcentagens, sem passar de `max` ao subir.
    Volume { delta: i32, max: u32 },
    ToggleMute,
}

/// Entradas da thread: pedidos da barra e avisos das callbacks da libpulse.
#[derive(Debug, Clone)]
pub enum Input {
    Command(Command),
    /// Algo mudou no servidor (sink ou servidor): perguntar de novo.
    Changed,
    /// Nome da saída padrão, respondido pelo servidor.
    Default(String),
    /// Estado lido da saída padrão.
    Sink(Snapshot),
    /// Mudou o estado da conexão.
    Context,
}

/// Cópia do sink padrão: nome, volume de cada canal (raw, 65536 = 100%) e mudo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    pub channels: Vec<u32>,
    pub muted: bool,
}

pub struct Audio {
    pub common: Common,
    icons: Icons,
    icon_size: f32,
    /// Ícone: mostrar, cor (`None` = a do estado) e lado (`true` = à direita do texto).
    show_icon: bool,
    icon_color: Option<Color>,
    icon_right: bool,
    show_text: bool,
    spacing: f32,
    format: String,
    step: i32,
    max_volume: u32,
    muted: Color,
    offline: Color,
    right_click: Option<String>,
    handle: Option<Sender<Input>>,
    level: Option<Level>,
    scroll_acc: f32,
}

struct Icons {
    muted: svg::Handle,
    low: svg::Handle,
    medium: svg::Handle,
    high: svg::Handle,
}

impl Icons {
    fn get(&self, icon: Icon) -> &svg::Handle {
        match icon {
            Icon::Muted => &self.muted,
            Icon::Low => &self.low,
            Icon::Medium => &self.medium,
            Icon::High => &self.high,
        }
    }
}

impl Audio {
    pub fn from_conf(r: &mut Reader, section: &str, common: Common) -> Self {
        // Vazio = só o ícone; ausente = o padrão. `Reader::string` não distingue os dois.
        let format = match r.conf.get(section, "format") {
            Some(v) => v.trim().to_string(),
            None => DEFAULT_FORMAT.to_string(),
        };
        Self {
            icons: Icons {
                muted: svg::Handle::from_memory(MUTED),
                low: svg::Handle::from_memory(LOW),
                medium: svg::Handle::from_memory(MEDIUM),
                high: svg::Handle::from_memory(HIGH),
            },
            icon_size: r.length_opt(section, "icon-size").unwrap_or(common.font_size + 3.0).max(6.0),
            show_icon: r.boolean(section, "show-icon", true),
            icon_color: r.color_opt(section, "icon-color").map(Into::into),
            icon_right: r.choice(section, "icon-position", &[("left", false), ("right", true)], false),
            show_text: r.boolean(section, "show-text", true),
            spacing: r.length(section, "spacing", 4.0),
            format,
            step: r.integer(section, "step", 1..=50, 5) as i32,
            max_volume: r.integer(section, "max-volume", 1..=150, 100) as u32,
            muted: r.color_opt(section, "muted-foreground").map(Into::into).unwrap_or(common.foreground),
            offline: r.color_opt(section, "offline-foreground").map(Into::into).unwrap_or(common.foreground),
            right_click: r.string(section, "right-click"),
            common,
            handle: None,
            level: None,
            scroll_acc: 0.0,
        }
    }

    /// Na recarga das cores, mantém a conexão, o estado e a rolagem que ainda não virou passo.
    pub fn adopt_state(&mut self, old: &Audio) {
        self.handle = old.handle.clone();
        self.level = old.level;
        self.scroll_acc = old.scroll_acc;
    }

    fn send(&self, command: Command) {
        if let Some(tx) = &self.handle {
            // Erro = a thread saiu (o módulo está sendo descartado); nada a fazer.
            let _ = tx.send(Input::Command(command));
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Bus(Event::Handle(tx)) => self.handle = Some(tx),
            Message::Bus(Event::Status(level)) => self.level = level,
            Message::Scroll(lines) => {
                let steps = take_steps(&mut self.scroll_acc, lines);
                if steps != 0 {
                    self.send(Command::Volume { delta: steps * self.step, max: self.max_volume });
                }
            }
            Message::ToggleMute => self.send(Command::ToggleMute),
            Message::Launch => {
                if let Some(command) = &self.right_click {
                    super::spawn::detached(command, "áudio");
                }
            }
        }
        Task::none()
    }

    pub fn view<'a>(&'a self, ctx: &BarContext<'a>) -> Element<'a, Message> {
        let icon = icon_for(self.level);
        let color = match self.level {
            None => self.offline,
            Some(level) if is_silent(level) => self.muted,
            Some(_) => ctx.foreground,
        };
        let icon_color = self.icon_color.unwrap_or(color);
        let symbol = self.show_icon.then(|| {
            svg(self.icons.get(icon).clone())
                .width(self.icon_size)
                .height(self.icon_size)
                .style(move |_, _| svg::Style { color: Some(icon_color) })
        });
        let label = self
            .level
            .filter(|_| self.show_text && !self.format.is_empty())
            .map(|level| format_text(&self.format, level.percent))
            .map(|label| text(label).size(self.common.font_size).font(ctx.font).color(color));
        let mut content = row![].spacing(self.spacing).align_y(iced::Alignment::Center);
        let parts: Vec<iced::Element<'a, Message>> = match (symbol, label) {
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

    /// Cliques e rolagem do módulo, por cima da aparência comum (veja `Module::view`).
    pub fn actions<'a>(&self, element: Element<'a, Message>) -> Element<'a, Message> {
        let area = mouse_area(element)
            .on_right_press(Message::Launch)
            .on_scroll(|delta| {
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / PIXELS_PER_LINE,
                };
                Message::Scroll(lines)
            })
            .interaction(mouse::Interaction::Pointer);
        if self.level.is_some() { area.on_press(Message::ToggleMute).into() } else { area.into() }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::run(watch).map(Message::Bus)
    }
}

/// Canal de eventos da thread da libpulse. A thread começa aqui e termina quando a barra
/// deixa de ouvir (o canal fecha).
fn watch() -> impl Stream<Item = Event> {
    let (tx, rx) = unbounded();
    let spawned = std::thread::Builder::new().name("rime-bar-audio".into()).spawn(move || pulse::run(tx));
    if let Err(e) = spawned {
        eprintln!("{}: áudio: não foi possível criar a thread: {e}", crate::PROGRAM);
    }
    rx
}

// ---------------------------------------------------------------------------------------------
// Parte pura: contas de volume, passos da rolagem, escolha do ícone e texto.
// ---------------------------------------------------------------------------------------------

/// Volume médio dos canais, em porcentagem (arredondado).
pub fn percent_of(channels: &[u32]) -> u32 {
    if channels.is_empty() {
        return 0;
    }
    let average = average_raw(channels);
    ((average * 100 + NORM / 2) / NORM) as u32
}

fn average_raw(channels: &[u32]) -> u64 {
    let sum: u64 = channels.iter().map(|&v| v as u64).sum();
    sum / channels.len() as u64
}

/// Porcentagem final depois de um passo `delta`. Subir para no `max`, sem baixar um volume que
/// já passou dele; descer não passa de 0.
pub fn target_percent(current: u32, delta: i32, max: u32) -> u32 {
    if delta >= 0 {
        current.saturating_add(delta as u32).min(max.max(current))
    } else {
        current.saturating_sub(delta.unsigned_abs())
    }
}

/// Novos volumes dos canais para a média `target` (em %), mantendo o balanço entre eles:
/// cada canal é escalado pelo mesmo fator. Sem volume nenhum, todos vão para `target`.
pub fn scale_channels(channels: &[u32], target: u32) -> Vec<u32> {
    if channels.is_empty() {
        return Vec::new();
    }
    let target_raw = target as u64 * NORM / 100;
    let current = average_raw(channels);
    if current == 0 {
        return vec![target_raw.min(PA_MAX) as u32; channels.len()];
    }
    channels
        .iter()
        .map(|&v| ((v as u64 * target_raw + current / 2) / current).min(PA_MAX) as u32)
        .collect()
}

/// Quantas porcentagens inteiras a rolagem já acumulada vale. O resto fica para depois
/// (touchpad manda muitos pixels pequenos).
pub fn take_steps(accumulated: &mut f32, lines: f32) -> i32 {
    *accumulated += lines;
    let whole = accumulated.trunc();
    *accumulated -= whole;
    whole as i32
}

/// Ícone para o nível: sem servidor, o riscado; mudo ou volume 0, o riscado também; depois
/// baixo (até 33%), médio (até 66%) e alto.
pub fn icon_for(level: Option<Level>) -> Icon {
    match level {
        None => Icon::Muted,
        Some(level) if is_silent(level) => Icon::Muted,
        Some(Level { percent, .. }) if percent <= 33 => Icon::Low,
        Some(Level { percent, .. }) if percent <= 66 => Icon::Medium,
        Some(_) => Icon::High,
    }
}

fn is_silent(level: Level) -> bool {
    level.muted || level.percent == 0
}

/// Texto do módulo: `{volume}` vira a porcentagem.
pub fn format_text(format: &str, percent: u32) -> String {
    format.replace("{volume}", &percent.to_string())
}

// ---------------------------------------------------------------------------------------------
// Thread da libpulse: conexão, eventos e ações. Tudo que toca o contexto fica aqui.
// ---------------------------------------------------------------------------------------------

mod pulse {
    use super::*;

    /// O que já foi dito à barra e ao stderr, para não repetir a cada tentativa.
    #[derive(Default)]
    struct Report {
        /// Último erro impresso; `None` quando a última tentativa deu certo (ou não houve).
        error: Option<String>,
        /// A barra já sabe que está sem servidor (`Status(None)` mandado). Começa `true`:
        /// o módulo começa sem estado.
        offline_sent: bool,
    }

    /// Roda para sempre: conecta, atende até a conexão cair e tenta de novo. Sai quando a
    /// barra deixa de ouvir.
    pub fn run(out: UnboundedSender<Event>) {
        let (input_tx, input_rx) = mpsc::channel::<Input>();
        if out.unbounded_send(Event::Handle(input_tx.clone())).is_err() {
            return;
        }
        let mut report = Report { error: None, offline_sent: true };
        loop {
            if out.is_closed() {
                return;
            }
            match session(&out, &input_tx, &input_rx, &mut report) {
                Ok(()) => return, // a barra não está mais ouvindo
                Err(e) => {
                    if report.error.as_deref() != Some(e.as_str()) {
                        eprintln!("{}: áudio: {e}; tentando de novo…", crate::PROGRAM);
                        report.error = Some(e);
                    }
                }
            }
            if !report.offline_sent {
                if out.unbounded_send(Event::Status(None)).is_err() {
                    return;
                }
                report.offline_sent = true;
            }
            // Espera a próxima tentativa; os pedidos da barra nesse intervalo não têm
            // servidor para ir, então são descartados.
            let deadline = Instant::now() + RETRY;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                match input_rx.recv_timeout(left) {
                    Ok(_) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }

    /// Uma conexão completa. `Ok(())` = a barra parou de ouvir; `Err` = sem servidor ou
    /// conexão perdida (a mensagem vai para o stderr).
    fn session(
        out: &UnboundedSender<Event>,
        input_tx: &Sender<Input>,
        input_rx: &Receiver<Input>,
        report: &mut Report,
    ) -> Result<(), String> {
        let mut ml = Mainloop::new().ok_or("não foi possível criar o mainloop da libpulse")?;
        let mut ctx = Context::new(&ml, crate::PROGRAM).ok_or("não foi possível criar o contexto da libpulse")?;
        ml.start().map_err(|e| format!("mainloop da libpulse: {e}"))?;
        let result = connected_session(out, input_tx, input_rx, &mut ml, &mut ctx, report);
        // Desmonta antes de soltar o contexto e o mainloop (nessa ordem).
        ml.lock();
        ctx.set_state_callback(None);
        ctx.set_subscribe_callback(None);
        ctx.disconnect();
        ml.unlock();
        ml.stop();
        result
    }

    fn connected_session(
        out: &UnboundedSender<Event>,
        input_tx: &Sender<Input>,
        input_rx: &Receiver<Input>,
        ml: &mut Mainloop,
        ctx: &mut Context,
        report: &mut Report,
    ) -> Result<(), String> {
        let state_tx = input_tx.clone();
        ml.lock();
        ctx.set_state_callback(Some(Box::new(move || {
            let _ = state_tx.send(Input::Context);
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
            if input_rx.recv().is_err() {
                return Ok(());
            }
        }

        let mut introspect = {
            ml.lock();
            let introspect = ctx.introspect();
            let events_tx = input_tx.clone();
            ctx.set_subscribe_callback(Some(Box::new(move |_, _, _| {
                let _ = events_tx.send(Input::Changed);
            })));
            let _ = ctx.subscribe(InterestMaskSet::SINK | InterestMaskSet::SERVER, |_| {});
            let _ = input_tx.send(Input::Changed); // estado inicial
            ml.unlock();
            introspect
        };
        if report.error.take().is_some() {
            eprintln!("{}: áudio: conectado ao servidor de áudio", crate::PROGRAM);
        }
        report.offline_sent = false;

        let mut current: Option<Snapshot> = None;
        loop {
            let Ok(input) = input_rx.recv() else { return Ok(()) };
            match input {
                Input::Command(command) => {
                    if let Some(snapshot) = current.as_mut() {
                        apply(ml, &mut introspect, snapshot, command);
                    }
                }
                Input::Changed => {
                    ml.lock();
                    let tx = input_tx.clone();
                    let _ = introspect.get_server_info(move |info| {
                        if let Some(name) = info.default_sink_name.as_deref() {
                            let _ = tx.send(Input::Default(name.to_string()));
                        }
                    });
                    ml.unlock();
                }
                Input::Default(name) => {
                    ml.lock();
                    let tx = input_tx.clone();
                    let _ = introspect.get_sink_info_by_name(&name, move |result| {
                        if let ListResult::Item(info) = result {
                            let snapshot = Snapshot {
                                name: info.name.as_deref().unwrap_or_default().to_string(),
                                channels: info.volume.get().iter().map(|v| v.0).collect(),
                                muted: info.mute,
                            };
                            let _ = tx.send(Input::Sink(snapshot));
                        }
                    });
                    ml.unlock();
                }
                Input::Sink(snapshot) => {
                    let level = Level { percent: percent_of(&snapshot.channels), muted: snapshot.muted };
                    current = Some(snapshot);
                    if out.unbounded_send(Event::Status(Some(level))).is_err() {
                        return Ok(());
                    }
                }
                Input::Context => {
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

    /// Aplica uma ação ao sink padrão. O estado guardado já sai mudado, para que rolagens
    /// seguidas (antes de o servidor responder) somem em vez de se perder.
    fn apply(ml: &mut Mainloop, introspect: &mut Introspector, snapshot: &mut Snapshot, command: Command) {
        match command {
            Command::Volume { delta, max } => {
                let current = percent_of(&snapshot.channels);
                let target = target_percent(current, delta, max);
                if target == current || snapshot.channels.is_empty() {
                    return;
                }
                snapshot.channels = scale_channels(&snapshot.channels, target);
                let mut volumes = ChannelVolumes::default();
                volumes.set_len(snapshot.channels.len() as u8);
                for (dst, &raw) in volumes.get_mut().iter_mut().zip(&snapshot.channels) {
                    *dst = Volume(raw);
                }
                ml.lock();
                let _ = introspect.set_sink_volume_by_name(&snapshot.name, &volumes, None);
                ml.unlock();
            }
            Command::ToggleMute => {
                snapshot.muted = !snapshot.muted;
                ml.lock();
                let _ = introspect.set_sink_mute_by_name(&snapshot.name, snapshot.muted, None);
                ml.unlock();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(percent: u32, muted: bool) -> Option<Level> {
        Some(Level { percent, muted })
    }

    #[test]
    fn percent_is_the_average_of_the_channels() {
        assert_eq!(percent_of(&[]), 0);
        assert_eq!(percent_of(&[NORM as u32]), 100);
        assert_eq!(percent_of(&[NORM as u32, NORM as u32 / 2]), 75);
        // Acima de 100% (amplificação) também é mostrado.
        assert_eq!(percent_of(&[(NORM * 3 / 2) as u32]), 150);
        // Arredonda para o inteiro mais próximo.
        assert_eq!(percent_of(&[NORM as u32 / 3]), 33);
        assert_eq!(percent_of(&[NORM as u32 * 2 / 3]), 67);
    }

    #[test]
    fn target_respects_step_and_limit() {
        assert_eq!(target_percent(50, 5, 100), 55);
        assert_eq!(target_percent(50, -5, 100), 45);
        assert_eq!(target_percent(98, 5, 100), 100, "não passa do limite");
        assert_eq!(target_percent(3, -5, 100), 0, "não desce de zero");
        // Já acima do limite (ajustado por fora): subir não baixa, descer funciona.
        assert_eq!(target_percent(120, 5, 100), 120);
        assert_eq!(target_percent(120, -5, 100), 115);
        assert_eq!(target_percent(140, 20, 150), 150);
    }

    #[test]
    fn scaling_keeps_the_balance() {
        let scaled = scale_channels(&[NORM as u32, NORM as u32 / 2], 50);
        assert_eq!(percent_of(&scaled), 50);
        // Esquerda o dobro da direita antes e depois.
        let ratio = scaled[0] as f64 / scaled[1] as f64;
        assert!((ratio - 2.0).abs() < 0.01, "ratio {ratio}");
        // Sem volume nenhum, todos os canais vão para o alvo.
        assert_eq!(percent_of(&scale_channels(&[0, 0], 40)), 40);
        assert!(scale_channels(&[], 40).is_empty());
        // Chega a 0 e a 150%, sem estourar.
        assert_eq!(scale_channels(&[NORM as u32], 0), vec![0]);
        assert_eq!(percent_of(&scale_channels(&[NORM as u32], 150)), 150);
    }

    #[test]
    fn fine_scroll_accumulates_until_a_step() {
        let mut acc = 0.0;
        assert_eq!(take_steps(&mut acc, 0.4), 0);
        assert_eq!(take_steps(&mut acc, 0.7), 1, "0.4 + 0.7 vale um passo");
        assert!((acc - 0.1).abs() < 1e-5, "sobra 0.1: {acc}");
        // Rolagem para baixo, com resto negativo.
        assert_eq!(take_steps(&mut acc, -2.5), -2);
        assert!((acc + 0.4).abs() < 1e-5, "sobra -0.4: {acc}");
        assert_eq!(take_steps(&mut acc, 3.0), 2);
    }

    #[test]
    fn icon_follows_level() {
        assert_eq!(icon_for(None), Icon::Muted, "sem servidor");
        assert_eq!(icon_for(level(50, true)), Icon::Muted, "mudo");
        assert_eq!(icon_for(level(0, false)), Icon::Muted, "volume 0");
        assert_eq!(icon_for(level(1, false)), Icon::Low);
        assert_eq!(icon_for(level(33, false)), Icon::Low);
        assert_eq!(icon_for(level(34, false)), Icon::Medium);
        assert_eq!(icon_for(level(66, false)), Icon::Medium);
        assert_eq!(icon_for(level(67, false)), Icon::High);
        assert_eq!(icon_for(level(150, false)), Icon::High);
    }

    /// Conexão real com o servidor de áudio, só leitura: não muda volume nem mudo. Rode com
    /// `cargo test -p rime-bar -- --ignored conecta_ao_servidor_real --nocapture`.
    #[test]
    #[ignore = "precisa de um servidor de áudio (PulseAudio ou pipewire-pulse) rodando"]
    fn conecta_ao_servidor_real() {
        use iced::futures::StreamExt;
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut events = Box::pin(watch());
            while let Some(event) = iced::futures::executor::block_on(events.next()) {
                if tx.send(format!("{event:?}")).is_err() {
                    break;
                }
            }
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(line) => {
                    let done = line.starts_with("Status(Some(");
                    seen.push(line);
                    if done {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        for line in &seen {
            println!("{line}");
        }
        assert!(seen.iter().any(|l| l.starts_with("Status(Some(")), "sem estado do servidor: {seen:?}");
    }

    #[test]
    fn format_fills_the_volume() {
        assert_eq!(format_text("{volume}%", 42), "42%");
        assert_eq!(format_text("vol {volume}", 7), "vol 7");
        assert_eq!(format_text("sem marca", 7), "sem marca");
    }
}
