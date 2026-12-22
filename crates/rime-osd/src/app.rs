//! Estado e interface do OSD: uma superfície layer-shell criada ao mostrar e removida ao
//! esconder.
//!
//! Uma mudança enquanto o OSD está na tela só troca o conteúdo; cada mudança reinicia o tempo
//! de exibição (`timeout`). O tempo é uma tarefa com geração: a tarefa antiga, quando acaba,
//! vê que não é mais a atual e não esconde nada.
//!
//! Sombra: a superfície é maior que a janela pela folga da sombra, e a margem desconta essa folga.
//! Assim a janela fica na posição de sempre e a sombra cabe na superfície. O OSD não recebe cliques.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use iced::alignment::Horizontal;
use iced::futures::channel::mpsc::unbounded;
use iced::futures::{stream, Stream, StreamExt};
use iced::widget::{column, container, row, svg, text, Space};
use iced::{Alignment, Border, Color, Element, Length, Padding, Shadow, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::value::{Corners, Sides};

use crate::brightness::{self, Level, Target, Targets};
use crate::config::{surface_margins, Orientation, Outputs, Settings};
use crate::dbus::{self, Command};
use crate::icons::Icons;
use crate::monitors;
use crate::volume;
use crate::PROGRAM;

/// Brilho inicial quando não há monitor DDC/CI (`outputs = none`): só simulado.
const VIRTUAL_BRIGHTNESS: u32 = 50;
/// Nome da saída simulada (sem DDC/CI).
const VIRTUAL_OUTPUT: &str = "simulado";
/// Altura de linha do texto (padrão do iced).
const LINE_HEIGHT: f32 = 1.3;
/// Altura do OSD vertical sem `height` (o conteúdo não tem altura natural para a barra de pé).
const VERTICAL_HEIGHT: f32 = 200.0;

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    /// Volume ou brilho (vem das threads de fundo).
    Source(Source),
    /// Pedido do D-Bus ou da CLI.
    Dbus(dbus::Event),
    /// O tempo de exibição da geração indicada acabou.
    Expire(u64),
    /// O tema, o `colors.conf`, o perfil ou o `.conf` mudou: relê a aparência.
    AppearanceChanged,
}

/// Eventos das threads de fundo.
#[derive(Debug, Clone)]
pub enum Source {
    Volume(volume::Event),
    Brightness(brightness::Event),
}

/// O que o fluxo de fundo precisa saber; é o dado do `Subscription::run_with`, então tem de
/// ser `Hash`. Fixo desde a partida (veja `App::plan`).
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
    /// `.conf` do programa (para observar mudanças) e o de `--config` (para recarregar).
    conf_path: Option<PathBuf>,
    custom: Option<PathBuf>,
    icons: Icons,
    /// Último estado do sink padrão (para saber se o volume mudou de fato).
    volume_last: Option<volume::Sink>,
    /// Brilho de cada saída; vazio = ainda não lido (ou nenhum monitor respondeu).
    levels: Vec<Level>,
    /// O que o fluxo de fundo monitora, fixado na partida: `[volume] show` e `[brightness] outputs`
    /// só valem após reiniciar (trocar o fluxo com o daemon rodando duplicaria o trabalhador de DDC/CI).
    plan: Plan,
    /// Canal para o trabalhador de brilho (`None` sem monitores DDC/CI).
    brightness_tx: Option<Sender<Targets>>,
    shown: Option<Shown>,
    /// Superfície do OSD, se estiver na tela.
    surface: Option<IcedId>,
    /// Saída onde a superfície está (`None` = a padrão: conf ou foco).
    surface_output: Option<String>,
    /// O aviso de "foco sem monitor casado" já foi para o log.
    fallback_warned: bool,
    /// Avisos já impressos (a recarga só imprime os novos).
    warned: std::collections::HashSet<String>,
    generation: u64,
}

impl App {
    pub fn new(settings: Settings, custom: Option<PathBuf>, conf_path: Option<PathBuf>) -> Self {
        // Sem DDC/CI o brilho é só simulado, a partir de um valor fixo.
        let levels = match settings.brightness.outputs {
            Outputs::None => vec![Level { output: VIRTUAL_OUTPUT.into(), percent: VIRTUAL_BRIGHTNESS }],
            _ => Vec::new(),
        };
        dbus::set_brightness_state(&levels);
        Self {
            plan: Self::plan(&settings),
            settings,
            conf_path,
            custom,
            icons: Icons::new(),
            volume_last: None,
            levels,
            brightness_tx: None,
            shown: None,
            surface: None,
            surface_output: None,
            fallback_warned: false,
            warned: std::collections::HashSet::new(),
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
            Subscription::run_with(self.plan.clone(), source).map(Message::Source),
            Subscription::run(dbus::service).map(Message::Dbus),
            Subscription::run_with(self.conf_path.clone(), appearance).map(|()| Message::AppearanceChanged),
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
            Message::AppearanceChanged => self.reload(),
            // Mensagens da própria biblioteca de superfícies (criar e remover).
            _ => Task::none(),
        }
    }

    /// Relê o `.conf`, o perfil e as cores. Se o OSD está na tela, recria a superfície com a
    /// aparência nova (o tempo de exibição continua). Com o `.conf` ilegível no meio de uma
    /// gravação, mantém o que está. `[volume] show` (só desligar, na hora) e os demais ajustes
    /// valem já; ligar o volume ou mudar `outputs` exige reiniciar (`plan`).
    fn reload(&mut self) -> Task<Message> {
        if let Some(path) = &self.conf_path
            && path.exists()
            && std::fs::read_to_string(path).is_err()
        {
            return Task::none();
        }
        let mut loaded = rime_core::reload(PROGRAM, crate::DEFAULT_CONF, self.custom.as_deref());
        let settings = Settings::from_conf(&loaded.conf, &loaded.palette, &mut loaded.diagnostics);
        for m in loaded.diagnostics.messages() {
            if self.warned.insert(m.clone()) {
                eprintln!("{PROGRAM}: {m}");
            }
        }
        // Mudou a saída configurada: a superfície tem de ir para outro monitor, então é recriada.
        // Senão, ela muda de tamanho, de âncora e de margem no lugar (criar uma superfície nova logo
        // depois de destruir a antiga demora até o compositor configurá-la).
        let moved = settings.monitor != self.settings.monitor;
        self.settings = settings;
        let Some(id) = self.surface else { return Task::none() };
        if moved {
            self.surface = None;
            let place = self.surface_output.clone();
            return Task::batch([Task::done(Message::RemoveWindow(id)), self.create_surface(place)]);
        }
        let (anchor, margin) = self.placement();
        Task::batch([
            Task::done(Message::SizeChange { id, size: self.size() }),
            Task::done(Message::AnchorChange { id, anchor }),
            Task::done(Message::MarginChange { id, margin }),
        ])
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
        // A saída simulada (`outputs = none`) não existe no niri: o OSD vai para o monitor padrão.
        let place = brightness::place(&self.levels, target, focused.as_deref()).filter(|name| name != VIRTUAL_OUTPUT);
        let value = brightness::reading(&self.levels, target, focused.as_deref()).unwrap_or(0);
        let output = brightness::place(&self.levels, target, focused.as_deref()).unwrap_or_default();
        self.show(Shown::Brightness { output, percent: value }, place)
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
        tasks.push(self.create_surface(place));
        tasks.push(timer);
        Task::batch(tasks)
    }

    /// Cria a superfície do OSD na saída `place` com o tamanho e a posição da configuração atual.
    fn create_surface(&mut self, place: Option<String>) -> Task<Message> {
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
        Task::done(Message::NewLayerShell { settings, id })
    }

    /// Folga da sombra da janela (zero sem sombra).
    fn extent(&self) -> Sides {
        self.settings.window.shadow.map(|sh| sh.extent()).unwrap_or_default()
    }

    /// Altura do conteúdo (sem a folga da sombra), se `height` não fixa a janela: a maior entre o
    /// ícone, o texto e a barra, mais o padding e a borda. Na vertical, sem `height`, é `VERTICAL_HEIGHT`.
    fn content_height(&self) -> f32 {
        let w = &self.settings.window;
        if w.height > 0.0 {
            return w.height;
        }
        if w.orientation == Orientation::Vertical {
            return VERTICAL_HEIGHT;
        }
        let mut content: f32 = 0.0;
        if w.show_icon {
            content = content.max(w.icon_size);
        }
        if w.show_text {
            content = content.max(w.font_size * LINE_HEIGHT);
        }
        if w.show_bar {
            content = content.max(self.settings.bar.height);
        }
        content + w.padding.vertical() + 2.0 * w.border_width
    }

    /// Tamanho da superfície: a janela (largura e altura) mais a folga da sombra.
    fn size(&self) -> (u32, u32) {
        let w = &self.settings.window;
        let e = self.extent();
        let width = w.width + e.horizontal();
        let height = self.content_height() + e.vertical();
        (width.round() as u32, height.round() as u32)
    }

    /// Âncora e margens (topo, direita, baixo, esquerda) para a posição configurada.
    fn placement(&self) -> (Anchor, (i32, i32, i32, i32)) {
        let edges = crate::config::edges(self.settings.position);
        let mut anchor = Anchor::empty();
        if edges.top {
            anchor |= Anchor::Top;
        }
        if edges.bottom {
            anchor |= Anchor::Bottom;
        }
        if edges.left {
            anchor |= Anchor::Left;
        }
        if edges.right {
            anchor |= Anchor::Right;
        }
        let [t, r, b, l] = surface_margins(edges, self.settings.margin, self.extent());
        (anchor, (t, r, b, l))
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
        let w = &s.window;
        let (handle, percent, muted, label) = match shown {
            Shown::Volume { percent, muted } => {
                let icon = volume::icon_for(percent, muted);
                let label = if muted { s.volume.muted_text.clone() } else { w.text_format.replace("{value}", &percent.to_string()) };
                (self.icons.volume(icon), percent, muted, label)
            }
            Shown::Brightness { percent, .. } => {
                (self.icons.sun(), percent, false, w.text_format.replace("{value}", &percent.to_string()))
            }
        };
        let color = if muted { s.volume.muted } else { w.icon_color.unwrap_or(w.foreground) };
        let text_color = if muted { s.volume.muted } else { w.text_color.unwrap_or(w.foreground) };
        let symbol = svg(handle.clone())
            .width(w.icon_size)
            .height(w.icon_size)
            .style(move |_, _| svg::Style { color: Some(color) });
        let vertical = w.orientation == Orientation::Vertical;
        let text_label = text(label)
            .size(w.font_size)
            .font(w.font)
            .color(text_color)
            .width(Length::Fixed(w.text_width))
            .align_x(if vertical { Horizontal::Center } else { Horizontal::Right });
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        if w.show_icon {
            parts.push(symbol.into());
        }
        if w.show_bar {
            parts.push(track(s, percent, muted, vertical));
        }
        if w.show_text {
            parts.push(text_label.into());
        }
        let content: Element<'_, Message> = if vertical {
            column(parts).spacing(w.spacing).align_x(Alignment::Center).width(Length::Fill).height(Length::Fill).into()
        } else {
            row(parts).spacing(w.spacing).align_y(Alignment::Center).width(Length::Fill).height(Length::Fill).into()
        };

        let (bg, edge, width) = (w.background, w.border, w.border_width);
        let radius: Corners = w.radius;
        let shadow: Shadow = w.shadow.map(Shadow::from).unwrap_or_default();
        let padding: Padding = Padding::from(w.padding);
        let window = container(content)
            .padding(padding)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border { color: edge, width, radius: radius.into() },
                shadow,
                ..Default::default()
            });
        // A folga da sombra fica fora da janela: a superfície é maior que ela.
        container(window).padding(Padding::from(self.extent())).width(Length::Fill).height(Length::Fill).into()
    }
}

/// Barra de nível. Contínua: preenchida até o percentual (até 100); acima de 100 fica cheia, na
/// cor `over-foreground`. Segmentada (`segments` > 0): N blocos iguais, todos desenhados (acesos
/// ou apagados), com o mesmo espaçamento e os mesmos cantos; o nível arredonda para o bloco inteiro
/// mais próximo, e um valor acima de 0 acende pelo menos um bloco. Mudo usa a cor do mudo. Na
/// vertical a barra fica de pé (cresce de baixo).
fn track<'a>(s: &'a Settings, percent: u32, muted: bool, vertical: bool) -> Element<'a, Message> {
    let bar = &s.bar;
    let fill: Color = if muted {
        s.volume.muted
    } else if percent > 100 {
        bar.over
    } else {
        bar.fill
    };
    let (width, height) = if vertical {
        (Length::Fixed(bar.height), Length::Fill)
    } else {
        (Length::Fill, Length::Fixed(bar.height))
    };
    let border = bar.border.unwrap_or(Color::TRANSPARENT);
    let border_width = if bar.border.is_some() { bar.border_width } else { 0.0 };
    let radius: Corners = bar.radius;

    if bar.segments > 0 {
        let n = bar.segments;
        let lit = if percent == 0 {
            0
        } else {
            ((percent.min(100) as f32 * n as f32 / 100.0).round() as usize).clamp(1, n)
        };
        let block = |on: bool| {
            let color = if on { fill } else { bar.background };
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(color.into()),
                    border: Border { color: border, width: border_width, radius: radius.into() },
                    ..Default::default()
                })
        };
        // Na vertical os blocos acendem de baixo para cima (o índice 0 é o de cima).
        let blocks: Vec<Element<'a, Message>> = (0..n)
            .map(|i| block(if vertical { n - 1 - i < lit } else { i < lit }).into())
            .collect();
        let stack: Element<'a, Message> = if vertical {
            column(blocks).spacing(bar.segment_spacing).width(Length::Fill).height(Length::Fill).into()
        } else {
            row(blocks).spacing(bar.segment_spacing).width(Length::Fill).height(Length::Fill).into()
        };
        return container(stack).width(width).height(height).into();
    }

    // Contínua: o preenchimento e o resto; na vertical, o preenchimento fica embaixo.
    let level = percent.min(100) as u16;
    let fill_radius = bar.fill_radius;
    let fill_block = |portion: u16| {
        container(Space::new())
            .width(if vertical { Length::Fill } else { Length::FillPortion(portion) })
            .height(if vertical { Length::FillPortion(portion) } else { Length::Fill })
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: Border { radius: fill_radius.into(), ..Default::default() },
                ..Default::default()
            })
    };
    let rest = |portion: u16| {
        Space::new()
            .width(if vertical { Length::Fill } else { Length::FillPortion(portion) })
            .height(if vertical { Length::FillPortion(portion) } else { Length::Fill })
    };
    let body: Element<'a, Message> = if vertical {
        let mut col = column![].width(Length::Fill).height(Length::Fill);
        if level < 100 {
            col = col.push(rest((100 - level).max(1)));
        }
        if level > 0 {
            col = col.push(fill_block(level.max(1)));
        }
        col.into()
    } else {
        let mut line = row![].height(Length::Fill);
        if level > 0 {
            line = line.push(fill_block(level.max(1)));
        }
        if level < 100 {
            line = line.push(rest((100 - level).max(1)));
        }
        line.into()
    };
    let track_bg = bar.background;
    container(body)
        .width(width)
        .height(height)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(track_bg.into()),
            border: Border { color: border, width: border_width, radius: radius.into() },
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

/// Fluxo da aparência: relê ao mudar o tema, as cores, o perfil ou o `.conf` dado.
fn appearance(conf: &Option<PathBuf>) -> impl Stream<Item = ()> + use<> {
    rime_core::watch::appearance_changes(conf.clone())
}
