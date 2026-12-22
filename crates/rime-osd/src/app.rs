//! Estado e interface do OSD: uma superfície layer-shell criada ao mostrar e removida ao
//! esconder.
//!
//! Uma mudança enquanto o OSD está na tela só troca o conteúdo; cada mudança reinicia o tempo
//! de exibição (`timeout`). O tempo é uma tarefa com geração: a tarefa antiga, quando acaba,
//! vê que não é mais a atual e não esconde nada.

use std::sync::mpsc::Sender;
use iced::alignment::Horizontal;
use iced::futures::channel::mpsc::unbounded;
use iced::futures::{stream, Stream, StreamExt};
use iced::widget::{container, row, svg, text, Space};
use iced::{Alignment, Border, Color, Element, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::{Conf, Diagnostics, Palette};

use crate::brightness::{self, Level, Target, Targets};
use crate::config::{Outputs, Position, Settings};
use crate::dbus::{self, Command};
use crate::icons::Icons;
use crate::monitors;
use crate::volume;
use crate::PROGRAM;

/// Brilho inicial quando não há monitor DDC/CI (`outputs = none`): só simulado.
const VIRTUAL_BRIGHTNESS: u32 = 50;
/// Nome da saída simulada (sem DDC/CI).
const VIRTUAL_OUTPUT: &str = "simulado";

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    /// Volume ou brilho (vem das threads de fundo).
    Source(Source),
    /// Pedido do D-Bus ou da CLI.
    Dbus(dbus::Event),
    /// O tempo de exibição da geração indicada acabou.
    Expire(u64),
    /// O tema ou o `colors.conf` mudou: reconverte as cores.
    PaletteChanged,
}

/// Eventos das threads de fundo.
#[derive(Debug, Clone)]
pub enum Source {
    Volume(volume::Event),
    Brightness(brightness::Event),
}

/// O que o fluxo de fundo precisa saber; é o dado do `Subscription::run_with`, então tem de
/// ser `Hash`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Plan {
    pub volume: bool,
    pub outputs: Outputs,
}

/// O que o OSD mostra.
///
/// `Brightness` guarda a saída cujo valor aparece, para corrigir a porcentagem se a escrita falhar.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Shown {
    Volume { percent: u32, muted: bool },
    Brightness { output: String, percent: u32 },
}

pub struct App {
    settings: Settings,
    /// Configuração lida na inicialização, para reconverter as cores ao trocar de tema.
    conf: Conf,
    icons: Icons,
    /// Último estado do sink padrão (para saber se o volume mudou de fato).
    volume_last: Option<volume::Sink>,
    /// Brilho de cada saída; vazio = ainda não lido (ou nenhum monitor respondeu).
    levels: Vec<Level>,
    /// Canal para o trabalhador de brilho (`None` sem monitores DDC/CI).
    brightness_tx: Option<Sender<Targets>>,
    shown: Option<Shown>,
    /// Superfície do OSD, se estiver na tela.
    surface: Option<IcedId>,
    /// Saída onde a superfície está (`None` = a padrão: conf ou foco).
    surface_output: Option<String>,
    /// O aviso de "foco sem monitor casado" já foi para o log.
    fallback_warned: bool,
    generation: u64,
}

impl App {
    pub fn new(settings: Settings, conf: Conf) -> Self {
        // Sem DDC/CI o brilho é só simulado, a partir de um valor fixo.
        let levels = match settings.brightness.outputs {
            Outputs::None => vec![Level { output: VIRTUAL_OUTPUT.into(), percent: VIRTUAL_BRIGHTNESS }],
            _ => Vec::new(),
        };
        dbus::set_brightness_state(&levels);
        Self {
            settings,
            conf,
            icons: Icons::new(),
            volume_last: None,
            levels,
            brightness_tx: None,
            shown: None,
            surface: None,
            surface_output: None,
            fallback_warned: false,
            generation: 0,
        }
    }

    pub fn namespace() -> String {
        PROGRAM.to_string()
    }

    /// Plano de fundo: o observador de volume (se o volume aparece) e o trabalhador de brilho.
    pub fn plan(settings: &Settings) -> Plan {
        Plan { volume: settings.volume.show, outputs: settings.brightness.outputs.clone() }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run_with(Self::plan(&self.settings), source).map(Message::Source),
            Subscription::run(dbus::service).map(Message::Dbus),
            Subscription::run(rime_core::watch::palette_changes).map(|()| Message::PaletteChanged),
        ])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Source(Source::Volume(volume::Event::Offline)) => {
                self.volume_last = None;
                Task::none()
            }
            Message::Source(Source::Volume(volume::Event::Sink(sink))) => {
                let (percent, muted) = (sink.percent, sink.muted);
                // Sempre guarda o estado; só mostra se o volume ou o mudo mudou de fato.
                let changed = volume::changed(&mut self.volume_last, sink);
                if changed && self.settings.volume.show {
                    self.show(Shown::Volume { percent, muted }, None)
                } else {
                    Task::none()
                }
            }
            Message::Source(Source::Brightness(brightness::Event::Target(tx))) => {
                self.brightness_tx = Some(tx);
                Task::none()
            }
            Message::Source(Source::Brightness(brightness::Event::Read(levels))) => {
                if levels.is_empty() {
                    eprintln!("{PROGRAM}: nenhum monitor respondeu ao DDC/CI; o brilho não muda");
                } else {
                    dbus::set_brightness_state(&levels);
                    self.levels = levels;
                }
                Task::none()
            }
            Message::Dbus(dbus::Event::Command(Command::Step(delta, target))) => self.brightness_step(delta, &target),
            Message::Dbus(dbus::Event::Command(Command::Set(percent, target))) => self.set_brightness(percent, &target),
            Message::Source(Source::Brightness(brightness::Event::Failed { output, target, actual })) => {
                // Só volta o nível se a saída ainda está no alvo que falhou; um pedido mais novo fica.
                let Some(next) = brightness::revert(&self.levels, &output, target, actual) else { return Task::none() };
                self.levels = next;
                dbus::set_brightness_state(&self.levels);
                // Se o OSD mostra o brilho dessa saída, corrige o número sem reiniciar o tempo.
                if let Some(Shown::Brightness { output: shown, percent }) = &mut self.shown
                    && *shown == output
                {
                    *percent = actual;
                }
                Task::none()
            }
            Message::Dbus(dbus::Event::Failed(msg)) => {
                eprintln!("{PROGRAM}: {msg}");
                std::process::exit(1);
            }
            Message::Expire(generation) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.shown = None;
                self.surface_output = None;
                match self.surface.take() {
                    Some(id) => Task::done(Message::RemoveWindow(id)),
                    None => Task::none(),
                }
            }
            Message::PaletteChanged => {
                let mut diag = Diagnostics::new(PROGRAM);
                let palette = Palette::load(&mut diag);
                self.settings = Settings::from_conf(&self.conf, &palette, &mut diag);
                diag.flush();
                Task::none()
            }
            // Mensagens da própria biblioteca de superfícies (criar e remover).
            _ => Task::none(),
        }
    }

    /// Passo no brilho nas saídas do alvo, cada uma sobre o próprio valor. Sem leitura, não há
    /// base para o passo.
    fn brightness_step(&mut self, delta: i32, target: &Target) -> Task<Message> {
        let Some(outputs) = self.chosen_outputs(target) else { return Task::none() };
        let next = brightness::step_levels(&self.levels, &outputs, delta);
        self.apply_levels(next, target)
    }

    /// Valor absoluto nas saídas do alvo (já limitado a 0–100 pelo chamador).
    fn set_brightness(&mut self, percent: u32, target: &Target) -> Task<Message> {
        let Some(outputs) = self.chosen_outputs(target) else { return Task::none() };
        let next = brightness::set_levels(&self.levels, &outputs, percent);
        self.apply_levels(next, target)
    }

    /// Saídas do alvo, com o aviso de foco sem monitor casado registrado uma vez. `None` (com
    /// aviso no log) se não há nada a escolher.
    fn chosen_outputs(&mut self, target: &Target) -> Option<Vec<String>> {
        let focused = rime_core::niri::focused_output();
        match brightness::choose(&self.levels, target, focused.as_deref()) {
            Ok(chosen) => {
                if let Some(note) = chosen.note.filter(|_| !self.fallback_warned) {
                    eprintln!("{PROGRAM}: {note}");
                    self.fallback_warned = true;
                }
                Some(chosen.outputs)
            }
            Err(e) => {
                eprintln!("{PROGRAM}: brilho: {e}");
                None
            }
        }
    }

    /// Guarda os novos valores, manda os alvos para o trabalhador e mostra o valor da saída do
    /// alvo, no monitor dela (o OSD aparece na hora, sem esperar o DDC/CI).
    fn apply_levels(&mut self, levels: Vec<Level>, target: &Target) -> Task<Message> {
        self.levels = levels;
        dbus::set_brightness_state(&self.levels);
        if let Some(tx) = &self.brightness_tx {
            let _ = tx.send(brightness::targets(&self.levels));
        }
        if !self.settings.brightness.show {
            return Task::none();
        }
        let focused = rime_core::niri::focused_output();
        let place = brightness::place(&self.levels, target, focused.as_deref());
        let value = brightness::reading(&self.levels, target, focused.as_deref()).unwrap_or(0);
        self.show(Shown::Brightness { output: place.clone().unwrap_or_default(), percent: value }, place)
    }

    /// Mostra `shown` numa superfície na saída `place` (`None` = a padrão: a do `.conf` ou a
    /// com foco). Se a superfície já está noutra saída, ela é trocada; senão só o conteúdo muda.
    /// Sempre reinicia o tempo de exibição.
    fn show(&mut self, shown: Shown, place: Option<String>) -> Task<Message> {
        self.shown = Some(shown);
        self.generation += 1;
        let generation = self.generation;
        let timeout = self.settings.timeout;
        let timer = Task::future(async move {
            tokio::time::sleep(timeout).await;
            Message::Expire(generation)
        });
        let mut tasks = Vec::new();
        if self.surface.is_some() && self.surface_output == place {
            tasks.push(timer);
            return Task::batch(tasks);
        }
        if let Some(old) = self.surface.take() {
            tasks.push(Task::done(Message::RemoveWindow(old)));
        }
        let id = IcedId::unique();
        self.surface = Some(id);
        self.surface_output = place.clone();
        let (anchor, margin) = self.placement();
        let settings = NewLayerShellSettings {
            size: Some(self.size()),
            layer: Layer::Overlay,
            anchor,
            // Sem zona exclusiva: não empurra as janelas nem a barra.
            exclusive_zone: None,
            margin: Some(margin),
            keyboard_interactivity: KeyboardInteractivity::None,
            output_option: self.output(place.as_deref()),
            // O OSD não captura o ponteiro: os cliques passam para o que está embaixo.
            events_transparent: true,
            namespace: Some(PROGRAM.to_string()),
        };
        tasks.push(Task::done(Message::NewLayerShell { settings, id }));
        tasks.push(timer);
        Task::batch(tasks)
    }

    /// Tamanho da superfície: a largura configurada e a altura do conteúdo mais o padding.
    fn size(&self) -> (u32, u32) {
        let w = &self.settings.window;
        let content = w.icon_size.max(w.font_size * LINE_HEIGHT);
        let height = content + 2.0 * (w.padding + w.border_width);
        (w.width.round() as u32, height.ceil() as u32)
    }

    /// Âncora e margens (topo, direita, baixo, esquerda) para a posição configurada.
    fn placement(&self) -> (Anchor, (i32, i32, i32, i32)) {
        let m = self.settings.margin.round() as i32;
        match self.settings.position {
            Position::Top => (Anchor::Top, (m, 0, 0, 0)),
            Position::Bottom => (Anchor::Bottom, (0, 0, m, 0)),
            // Sem âncora vertical, o compositor centraliza na tela.
            Position::Center => (Anchor::empty(), (0, 0, 0, 0)),
        }
    }

    /// Saída onde aparece: a pedida (o monitor que mudou), senão a do `.conf` (`monitor`), senão
    /// a que tem o foco no niri.
    fn output(&self, place: Option<&str>) -> OutputOption {
        let name = place.map(str::to_string).or_else(|| self.settings.monitor.clone());
        match name.or_else(rime_core::niri::focused_output) {
            Some(name) => OutputOption::OutputName(name),
            None => OutputOption::Active,
        }
    }

    pub fn view(&self, _window: IcedId) -> Element<'_, Message> {
        let Some(shown) = self.shown.clone() else {
            return Space::new().into();
        };
        let s = &self.settings;
        let (handle, percent, muted, label) = match shown {
            Shown::Volume { percent, muted } => {
                let icon = volume::icon_for(percent, muted);
                let label = if muted { "mudo".to_string() } else { format!("{percent}%") };
                (self.icons.volume(icon), percent, muted, label)
            }
            Shown::Brightness { percent, .. } => (self.icons.sun(), percent, false, format!("{percent}%")),
        };
        let color = if muted { s.volume.muted } else { s.window.foreground };
        let symbol = svg(handle.clone())
            .width(s.window.icon_size)
            .height(s.window.icon_size)
            .style(move |_, _| svg::Style { color: Some(color) });
        let label = text(label)
            .size(s.window.font_size)
            .font(s.window.font)
            .color(color)
            .width(Length::Fixed(s.window.font_size * LABEL_EMS))
            .align_x(Horizontal::Right);
        let content = row![symbol, track(s, percent, muted), label]
            .spacing(s.window.spacing)
            .align_y(Alignment::Center);

        let (bg, edge, radius, width) = (s.window.background, s.window.border, s.window.radius, s.window.border_width);
        container(content)
            .padding(s.window.padding)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border { color: edge, width, radius: radius.into() },
                ..Default::default()
            })
            .into()
    }
}

/// Altura de linha do texto (padrão do iced).
const LINE_HEIGHT: f32 = 1.3;
/// Largura reservada para a porcentagem, em múltiplos do tamanho da fonte ("150%" cabe).
const LABEL_EMS: f32 = 3.2;

/// Barra de nível: preenchida até o percentual (até 100); acima de 100 fica cheia, na cor
/// `over-foreground`. Mudo usa a cor do mudo.
fn track<'a>(s: &Settings, percent: u32, muted: bool) -> Element<'a, Message> {
    let level = percent.min(100) as u16;
    let fill: Color = if muted {
        s.volume.muted
    } else if percent > 100 {
        s.bar.over
    } else {
        s.bar.fill
    };
    let radius = s.bar.radius;
    let mut bar = row![].height(Length::Fill);
    if level > 0 {
        bar = bar.push(
            container(Space::new())
                .width(Length::FillPortion(level))
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(fill.into()),
                    border: Border { radius: radius.into(), ..Default::default() },
                    ..Default::default()
                }),
        );
    }
    if level < 100 {
        bar = bar.push(Space::new().width(Length::FillPortion(100 - level)).height(Length::Fill));
    }
    let track_bg = s.bar.background;
    container(bar)
        .width(Length::Fill)
        .height(Length::Fixed(s.bar.height))
        .clip(true)
        .style(move |_| container::Style {
            background: Some(track_bg.into()),
            border: Border { radius: radius.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// Fluxo de fundo: observador de volume (thread própria) e trabalhador de brilho (thread
/// própria, com a leitura inicial dos monitores). Os dois avisam por canais que viram um só
/// fluxo.
fn source(plan: &Plan) -> impl Stream<Item = Source> + use<> {
    let (vol_tx, vol_rx) = unbounded();
    let (br_tx, br_rx) = unbounded();
    if plan.volume {
        let spawned = std::thread::Builder::new().name("rime-osd-volume".into()).spawn(move || volume::run(vol_tx));
        if let Err(e) = spawned {
            eprintln!("{PROGRAM}: não foi possível criar a thread do volume: {e}");
        }
    }
    if plan.outputs != Outputs::None {
        let matching = monitors::discover();
        for w in &matching.warnings {
            eprintln!("{PROGRAM}: {w}");
        }
        let (selected, missing) = brightness::select(&plan.outputs, &matching.found);
        for name in missing {
            eprintln!("{PROGRAM}: {name}: sem barramento DDC/CI casado com a saída (brilho ignorado)");
        }
        brightness::start(selected, br_tx);
    }
    stream::select(vol_rx.map(Source::Volume), br_rx.map(Source::Brightness))
}
