//! Uma superfície na camada de fundo (layer-shell `background`) em cada monitor.
//!
//! As imagens são decodificadas numa thread; até a nova ficar pronta, o monitor continua
//! com a anterior (sem piscar a cor de fundo). Monitores com a mesma imagem compartilham
//! a decodificação.
//!
//! O iced também envia imagens grandes à GPU em segundo plano e não as desenha até lá.
//! Por isso, por alguns segundos depois da troca, a imagem anterior continua desenhada
//! por baixo da nova.
//!
//! Para o rime-lock, a imagem do primeiro monitor também é gravada já decodificada e no
//! tamanho da tela (`lock.rgba`, veja `rime_core::wallpaper`), numa thread à parte.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use iced::widget::image::Handle;
use iced::widget::{Space, container, image, stack};
use iced::{Element, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;

use crate::config::Config;
use crate::niri;
use crate::source::Source;

/// De quanto em quanto tempo o `.conf` do rime-bg é conferido. As cores (tema e
/// `colors.conf`) não entram aqui: chegam pelo aviso `palette_changes` (inotify).
const WATCH: Duration = Duration::from_secs(2);

/// Quanto tempo a imagem anterior fica por baixo da nova (envio à GPU em andamento).
const OVERLAP: Duration = Duration::from_secs(3);

/// Imagem na tela de um monitor.
struct Shown {
    current: Handle,
    /// A anterior, desenhada por baixo até `since + OVERLAP`.
    previous: Option<Handle>,
    since: Instant,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
pub enum Message {
    Niri(niri::Event),
    /// Confere se é hora de trocar a imagem das pastas.
    Rotate,
    /// Confere se a configuração mudou no disco.
    CheckConfig,
    /// O tema ou o `colors.conf` mudou: recarrega a paleta e a configuração.
    PaletteChanged,
    /// Imagem decodificada (ou o erro).
    Decoded(PathBuf, Result<Handle, String>),
    /// Uma superfície foi fechada pelo layershellev (o monitor sumiu).
    WindowClosed(IcedId),
}

struct Surface {
    output: String,
    id: IcedId,
}

pub struct App {
    config: Config,
    /// `--config`, se usado (senão o arquivo padrão do programa).
    custom: Option<PathBuf>,
    stamps: Vec<Option<SystemTime>>,
    outputs: Vec<String>,
    /// Tamanho físico dos monitores que o informam.
    sizes: HashMap<String, (u32, u32)>,
    /// Último pedido de cópia para o rime-lock (imagem, tamanho).
    lock_cache: Option<(PathBuf, (u32, u32))>,
    surfaces: Vec<Surface>,
    sources: HashMap<String, Source>,
    /// Imagem na tela de cada monitor.
    shown: HashMap<String, Shown>,
    /// Imagens decodificadas que algum monitor usa.
    images: HashMap<PathBuf, Handle>,
    /// Em decodificação.
    pending: HashSet<PathBuf>,
    last_error: Option<String>,
}

impl App {
    pub fn new(config: Config, custom: Option<PathBuf>) -> Self {
        let mut app = Self {
            config,
            stamps: Vec::new(),
            custom,
            outputs: Vec::new(),
            sizes: HashMap::new(),
            lock_cache: None,
            surfaces: Vec::new(),
            sources: HashMap::new(),
            shown: HashMap::new(),
            images: HashMap::new(),
            pending: HashSet::new(),
            last_error: None,
        };
        app.stamps = app.read_stamps();
        app
    }

    pub fn namespace() -> String {
        crate::PROGRAM.to_string()
    }

    /// Arquivos conferidos por polling: só o `.conf` do programa (a paleta é observada
    /// pelo inotify, em `palette_changes`).
    fn watched(&self) -> Vec<PathBuf> {
        self.custom.clone().or_else(|| rime_core::paths::program_conf(crate::PROGRAM)).into_iter().collect()
    }

    fn read_stamps(&self) -> Vec<Option<SystemTime>> {
        self.watched().iter().map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).collect()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(niri::events).map(Message::Niri),
            iced::window::close_events().map(Message::WindowClosed),
            iced::time::every(WATCH).map(|_| Message::CheckConfig),
            Subscription::run(rime_core::watch::palette_changes).map(|()| Message::PaletteChanged),
        ];
        if self.sources.values().any(|s| s.len() > 1) || self.shown.values().any(|s| s.previous.is_some()) {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Rotate));
        }
        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Niri(niri::Event::Outputs(outputs, sizes)) => {
                if self.last_error.take().is_some() {
                    eprintln!("{}: conectado ao niri", crate::PROGRAM);
                }
                self.outputs = outputs;
                self.sizes = sizes;
                let surfaces = self.sync();
                Task::batch([surfaces, self.request_images()])
            }
            Message::Niri(niri::Event::Disconnected(error)) => {
                if self.last_error.as_ref() != Some(&error) {
                    eprintln!("{}: {error}; tentando de novo…", crate::PROGRAM);
                    self.last_error = Some(error);
                }
                Task::none()
            }
            Message::Rotate => {
                for shown in self.shown.values_mut() {
                    if shown.previous.is_some() && shown.since.elapsed() >= OVERLAP {
                        shown.previous = None;
                    }
                }
                let mut changed = false;
                for (output, source) in self.sources.iter_mut() {
                    changed |= source.tick(self.config.look(output));
                }
                if changed { self.request_images() } else { Task::none() }
            }
            Message::CheckConfig => {
                let stamps = self.read_stamps();
                if stamps != self.stamps {
                    self.stamps = stamps;
                    if self.reload() {
                        return self.request_images();
                    }
                }
                Task::none()
            }
            Message::PaletteChanged => {
                if self.reload() { self.request_images() } else { Task::none() }
            }
            Message::WindowClosed(id) => {
                // Fechamentos pedidos pelo próprio app (RemoveWindow) já tiraram o id de
                // `surfaces`; só o que ainda consta aqui é uma queda externa (monitor que sumiu).
                let Some(pos) = self.surfaces.iter().position(|s| s.id == id) else {
                    return Task::none();
                };
                let surface = self.surfaces.remove(pos);
                // A imagem anterior por baixo (sobreposição) era da superfície que morreu:
                // a nova começa só com a atual.
                if let Some(shown) = self.shown.get_mut(&surface.output) {
                    shown.previous = None;
                }
                // Recria o fundo se o niri ainda listar o monitor.
                self.sync()
            }
            Message::Decoded(path, result) => {
                self.pending.remove(&path);
                match result {
                    Ok(handle) => {
                        self.images.insert(path, handle);
                        self.apply_images();
                    }
                    Err(e) => eprintln!("{}: não foi possível abrir {}: {e}", crate::PROGRAM, path.display()),
                }
                Task::none()
            }
            // Mensagens de controle das superfícies são tratadas pelo iced_layershell.
            _ => Task::none(),
        }
    }

    /// Relê a configuração do disco e recomeça as imagens dos monitores. Devolve se mudou.
    fn reload(&mut self) -> bool {
        let mut loaded = rime_core::load(crate::PROGRAM, crate::DEFAULT_CONF, self.custom.as_deref());
        let config = Config::from_conf(&loaded.conf, &loaded.palette, &mut loaded.diagnostics);
        loaded.diagnostics.flush();
        if config != self.config {
            eprintln!("{}: configuração relida", crate::PROGRAM);
            let old = std::mem::replace(&mut self.config, config);
            // Só recomeça a sequência de imagens (pasta, intervalo, ordem) quando isso mudou;
            // trocar só as cores não deve pular para a primeira imagem da pasta.
            let config = &self.config;
            self.sources.retain(|output, _| {
                let (before, after) = (old.look(output), config.look(output));
                before.image == after.image && before.interval == after.interval && before.order == after.order
            });
            self.ensure_sources();
            return true;
        }
        false
    }

    /// Mostra as imagens já decodificadas e pede as que faltam.
    fn request_images(&mut self) -> Task<Message> {
        self.apply_images();
        let wanted: HashSet<PathBuf> = self.sources.values().filter_map(|s| s.current().map(PathBuf::from)).collect();
        let mut tasks = Vec::new();
        for path in wanted {
            if self.images.contains_key(&path) || !self.pending.insert(path.clone()) {
                continue;
            }
            tasks.push(Task::perform(decode(path.clone()), move |r| Message::Decoded(path.clone(), r)));
        }
        Task::batch(tasks)
    }

    /// Põe em cada monitor a sua imagem, se já estiver decodificada, e descarta as que
    /// nenhum monitor usa mais.
    fn apply_images(&mut self) {
        for (output, source) in &self.sources {
            match source.current() {
                Some(path) => {
                    if let Some(handle) = self.images.get(path) {
                        match self.shown.get_mut(output) {
                            Some(shown) if shown.current.id() == handle.id() => {}
                            Some(shown) => {
                                let old = std::mem::replace(&mut shown.current, handle.clone());
                                shown.previous = Some(old);
                                shown.since = Instant::now();
                            }
                            None => {
                                let shown = Shown { current: handle.clone(), previous: None, since: Instant::now() };
                                self.shown.insert(output.clone(), shown);
                            }
                        }
                    }
                }
                None => {
                    self.shown.remove(output);
                }
            }
        }
        self.shown.retain(|o, _| self.sources.contains_key(o));
        let current: HashSet<&std::path::Path> = self.sources.values().filter_map(Source::current).collect();
        self.images.retain(|p, _| current.contains(p.as_path()));
        // Conta aos outros programas (ex.: rime-lock) qual imagem está em cada monitor.
        let entries: Vec<(String, PathBuf)> = self
            .sources
            .iter()
            .filter_map(|(output, source)| source.current().map(|p| (output.clone(), p.to_path_buf())))
            .collect();
        rime_core::wallpaper::write_current(&entries);
        self.update_lock_cache(&entries);
    }

    /// Gera, numa thread, a cópia pronta da imagem do primeiro monitor (em ordem de nome)
    /// para o rime-lock, no tamanho do maior monitor, se ela ainda não existe.
    fn update_lock_cache(&mut self, entries: &[(String, PathBuf)]) {
        let Some((_, path)) = entries.iter().min_by(|a, b| a.0.cmp(&b.0)) else { return };
        let known = self.outputs.iter().filter_map(|o| self.sizes.get(o));
        let Some(size) = known.fold(None, |acc: Option<(u32, u32)>, &(w, h)| {
            Some(acc.map_or((w, h), |(aw, ah)| (aw.max(w), ah.max(h))))
        }) else {
            return;
        };
        // Mesmo caminho que vai para `current` (que o rime-lock lê).
        let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
        let wanted = (path.clone(), size);
        if self.lock_cache.as_ref() == Some(&wanted) {
            return;
        }
        self.lock_cache = Some(wanted);
        std::thread::spawn(move || {
            // Já existe com esse tamanho (ex.: depois de reiniciar o rime-bg).
            if rime_core::wallpaper::read_lock_cache(&path).is_some_and(|(w, h, _)| (w, h) == size) {
                return;
            }
            if let Err(e) = write_lock_cache(&path, size) {
                eprintln!("{}: não foi possível gerar a cópia para o rime-lock de {}: {e}", crate::PROGRAM, path.display());
            }
        });
    }

    fn ensure_sources(&mut self) {
        for output in &self.outputs {
            if !self.sources.contains_key(output) {
                let look = self.config.look(output);
                let source = Source::new(look);
                if let Some(path) = &look.image
                    && source.len() == 0
                {
                    eprintln!("{}: nenhuma imagem em {} (monitor {output})", crate::PROGRAM, path.display());
                }
                self.sources.insert(output.clone(), source);
            }
        }
        self.sources.retain(|o, _| self.outputs.contains(o));
    }

    /// Cria superfícies para monitores novos e remove as de monitores que sumiram.
    fn sync(&mut self) -> Task<Message> {
        self.ensure_sources();
        let mut tasks = Vec::new();
        self.surfaces.retain(|s| {
            let keep = self.outputs.contains(&s.output);
            if !keep {
                tasks.push(Task::done(Message::RemoveWindow(s.id)));
            }
            keep
        });
        for output in &self.outputs {
            if self.surfaces.iter().any(|s| &s.output == output) {
                continue;
            }
            let id = IcedId::unique();
            tasks.push(Task::done(Message::NewLayerShell { settings: layer_settings(output), id }));
            self.surfaces.push(Surface { output: output.clone(), id });
        }
        Task::batch(tasks)
    }

    pub fn view(&self, window: IcedId) -> Element<'_, Message> {
        let Some(surface) = self.surfaces.iter().find(|s| s.id == window) else {
            return Space::new().into();
        };
        let look = self.config.look(&surface.output);
        let fit = look.mode.content_fit();
        let picture = |h: &Handle| image(h.clone()).content_fit(fit).width(Length::Fill).height(Length::Fill);
        let content: Element<'_, Message> = match self.shown.get(&surface.output) {
            Some(Shown { current, previous: Some(previous), .. }) => {
                stack![picture(previous), picture(current)].width(Length::Fill).height(Length::Fill).into()
            }
            Some(Shown { current, .. }) => picture(current).into(),
            None => Space::new().into(),
        };
        let color = look.color;
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .center(Length::Fill)
            .style(move |_| container::Style { background: Some(color.into()), ..container::Style::default() })
            .into()
    }
}

/// Decodifica numa thread (imagens grandes levam tempo, sobretudo sem `--release`).
async fn decode(path: PathBuf) -> Result<Handle, String> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let result = ::image::ImageReader::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|r| r.with_guessed_format().map_err(|e| e.to_string()))
            .and_then(|r| r.decode().map_err(|e| e.to_string()))
            .map(|img| {
                let rgba = img.into_rgba8();
                let (w, h) = rgba.dimensions();
                Handle::from_rgba(w, h, rgba.into_raw())
            });
        let _ = tx.send(result);
    });
    rx.await.unwrap_or_else(|_| Err("a decodificação foi interrompida".into()))
}

/// Decodifica `path`, cobre `(largura, altura)` cortando ao centro (como
/// `ContentFit::Cover`) e grava a cópia para o rime-lock.
fn write_lock_cache(path: &Path, (width, height): (u32, u32)) -> Result<(), String> {
    let img = ::image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let rgba = img.resize_to_fill(width, height, ::image::imageops::FilterType::Triangle).into_rgba8();
    let (w, h) = rgba.dimensions();
    rime_core::wallpaper::write_lock_cache(path, w, h, rgba.as_raw()).map_err(|e| e.to_string())
}

fn layer_settings(output: &str) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((0, 0)),
        layer: Layer::Background,
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        // -1: ignora as zonas reservadas (barra): o fundo cobre a tela inteira. Também é o
        // que o niri exige para `place-within-backdrop` (fundo atrás da visão geral).
        exclusive_zone: Some(-1),
        margin: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: OutputOption::OutputName(output.to_string()),
        // Cliques e rolagem passam direto: o fundo não captura nada.
        events_transparent: true,
        namespace: Some(crate::PROGRAM.to_string()),
    }
}
