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

use iced::futures::{Stream, StreamExt};
use iced::widget::image::Handle;
use iced::widget::{Space, container, image, stack};
use iced::{Element, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption};
use iced_layershell::to_layer_message;
use rime_core::watch::Target;

use crate::config::Config;
use crate::niri;
use crate::source::Source;

/// Quanto tempo a imagem anterior fica por baixo da nova (envio à GPU em andamento).
const OVERLAP: Duration = Duration::from_secs(3);

/// Data de modificação e tamanho de um arquivo de imagem. Muda quando ele é substituído,
/// mesmo no mesmo caminho: é o que decide se a decodificação ainda vale.
type Stamp = (SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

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
    /// O `.conf` mudou no disco. `initial` é o aviso que sai logo depois de armar o
    /// observador: relê sem avisar se nada mudou.
    ConfigChanged { initial: bool },
    /// Um arquivo ou pasta de imagens mudou: relê as pastas e confere as imagens.
    ImagesChanged,
    /// O tema ou o `colors.conf` mudou: recarrega a paleta e a configuração.
    PaletteChanged,
    /// Imagem decodificada (ou o erro), lida com o `Stamp` que tinha ao começar.
    Decoded(PathBuf, Option<Stamp>, Result<Handle, String>),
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
    outputs: Vec<String>,
    /// Tamanho físico dos monitores que o informam.
    sizes: HashMap<String, (u32, u32)>,
    /// Último pedido de cópia para o rime-lock (imagem, tamanho, data e tamanho do arquivo).
    lock_cache: Option<(PathBuf, (u32, u32), Option<Stamp>)>,
    surfaces: Vec<Surface>,
    sources: HashMap<String, Source>,
    /// Imagem na tela de cada monitor.
    shown: HashMap<String, Shown>,
    /// Imagens decodificadas que algum monitor usa, com o `Stamp` do arquivo lido.
    images: HashMap<PathBuf, (Option<Stamp>, Handle)>,
    /// Em decodificação (com o `Stamp` que tinha ao começar).
    pending: HashSet<(PathBuf, Option<Stamp>)>,
    last_error: Option<String>,
}

impl App {
    pub fn new(config: Config, custom: Option<PathBuf>) -> Self {
        Self {
            config,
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
        }
    }

    pub fn namespace() -> String {
        crate::PROGRAM.to_string()
    }

    /// O `.conf` do programa (ou o de `--config`).
    fn conf_path(&self) -> Option<PathBuf> {
        self.custom.clone().or_else(|| rime_core::paths::program_conf(crate::PROGRAM))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(niri::events).map(Message::Niri),
            iced::window::close_events().map(Message::WindowClosed),
            Subscription::run(|| rime_core::watch::appearance_changes(None)).map(|()| Message::PaletteChanged),
        ];
        // A identidade de cada assinatura inclui o caminho: ela é refeita só quando ele muda.
        if let Some(conf) = self.conf_path() {
            subs.push(Subscription::run_with(ConfFile(conf), config_changes));
        }
        let images = ImageSet(image_targets(&self.config));
        if !images.0.is_empty() {
            subs.push(Subscription::run_with(images, image_changes));
        }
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
            Message::ConfigChanged { initial } => {
                if self.reload(!initial) { self.request_images() } else { Task::none() }
            }
            Message::ImagesChanged => {
                // As pastas são relidas (mantendo a imagem atual); os arquivos trocados no
                // lugar são vistos pelo `Stamp` em `request_images`.
                for source in self.sources.values_mut() {
                    source.refresh();
                }
                self.request_images()
            }
            Message::PaletteChanged => {
                if self.reload(true) { self.request_images() } else { Task::none() }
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
            Message::Decoded(path, st, result) => {
                self.pending.remove(&(path.clone(), st));
                match result {
                    Ok(handle) if stamp(&path) == st => {
                        self.images.insert(path, (st, handle));
                        self.apply_images();
                    }
                    // O arquivo mudou durante a decodificação: este resultado é de outra versão.
                    // Pede a nova aqui, porque a mudança pode ter sido só de metadados (touch,
                    // cp -p), que o filtro do watch ignora. Com o arquivo estável, a nova
                    // versão bate com o Stamp e não há novo pedido.
                    Ok(_) => return self.request_images(),
                    // Arquivo ainda sendo copiado: o próximo evento tenta de novo.
                    Err(e) => eprintln!("{}: não foi possível abrir {}: {e}", crate::PROGRAM, path.display()),
                }
                Task::none()
            }
            // Mensagens de controle das superfícies são tratadas pelo iced_layershell.
            _ => Task::none(),
        }
    }

    /// Relê a configuração do disco e recomeça as imagens dos monitores. Devolve se mudou.
    /// Os avisos do `.conf` saem se `verbose` ou se a configuração mudou (sem isso, o aviso
    /// inicial repetiria os avisos do arranque).
    fn reload(&mut self, verbose: bool) -> bool {
        let mut loaded = rime_core::reload(crate::PROGRAM, crate::DEFAULT_CONF, self.custom.as_deref());
        let config = Config::from_conf(&loaded.conf, &loaded.palette, &mut loaded.diagnostics);
        if verbose || config != self.config {
            loaded.diagnostics.flush();
        }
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

    /// Mostra as imagens já decodificadas e pede as que faltam. Uma imagem é pedida de novo
    /// quando o arquivo mudou (outro `Stamp`); a versão antiga continua na tela até a nova.
    fn request_images(&mut self) -> Task<Message> {
        self.apply_images();
        let wanted: HashSet<PathBuf> = self.sources.values().filter_map(|s| s.current().map(PathBuf::from)).collect();
        let mut tasks = Vec::new();
        for path in wanted {
            let st = stamp(&path);
            if self.images.get(&path).is_some_and(|(s, _)| *s == st) || !self.pending.insert((path.clone(), st)) {
                continue;
            }
            tasks.push(Task::perform(decode(path.clone()), move |r| Message::Decoded(path.clone(), st, r)));
        }
        Task::batch(tasks)
    }

    /// Põe em cada monitor a sua imagem, se já estiver decodificada, e descarta as que
    /// nenhum monitor usa mais.
    fn apply_images(&mut self) {
        for (output, source) in &self.sources {
            match source.current() {
                Some(path) => {
                    if let Some((_, handle)) = self.images.get(path) {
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
    /// para o rime-lock, no tamanho do maior monitor, se ela ainda não existe ou se o
    /// arquivo mudou (`read_lock_cache` confere a data e o tamanho da origem).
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
        // Com o `Stamp`: se o arquivo for substituído no mesmo caminho, a cópia é refeita.
        let wanted = (path.clone(), size, stamp(&path));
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

/// Os caminhos observados pelo rime-bg: a pasta ou o arquivo de imagem de cada monitor (e do
/// padrão). Ordenados e sem repetição, para que a identidade da assinatura só mude quando a
/// lista muda.
#[derive(Hash)]
struct ImageSet(Vec<Target>);

fn image_targets(config: &Config) -> Vec<Target> {
    let mut targets: Vec<Target> = std::iter::once(&config.default)
        .chain(config.outputs.iter().map(|(_, look)| look))
        .filter_map(|look| look.image.as_ref())
        .map(|p| if p.is_dir() { Target::Dir { path: p.clone(), ext: None } } else { Target::File(p.clone()) })
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

/// O `.conf` observado (o caminho na identidade da assinatura).
#[derive(Hash)]
struct ConfFile(PathBuf);

/// Avisos do `.conf`: o primeiro (logo após armar) é marcado como `initial`.
fn config_changes(file: &ConfFile) -> impl Stream<Item = Message> + use<> {
    rime_core::watch::paths_changes(vec![Target::File(file.0.clone())])
        .enumerate()
        .map(|(i, ())| Message::ConfigChanged { initial: i == 0 })
}

/// Avisos das imagens (pastas e arquivos).
fn image_changes(set: &ImageSet) -> impl Stream<Item = Message> + use<> {
    rime_core::watch::paths_changes(set.0.clone()).map(|()| Message::ImagesChanged)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Mode, Order};

    fn look(image: Option<PathBuf>) -> crate::config::Look {
        crate::config::Look {
            image,
            mode: Mode::Fill,
            color: iced::Color::BLACK,
            interval: Duration::ZERO,
            order: Order::Sequential,
        }
    }

    #[test]
    fn image_targets_are_folders_files_sorted_and_unique() {
        let dir = std::env::temp_dir().join(format!("rime-bg-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("um.png");
        std::fs::write(&file, b"x").unwrap();

        // Sem imagem nenhuma: nada a observar.
        let vazio = Config { default: look(None), outputs: Vec::new() };
        assert!(image_targets(&vazio).is_empty());

        // O padrão é uma pasta e DP-1 usa a mesma: uma entrada só. DP-2 usa um arquivo.
        let config = Config {
            default: look(Some(dir.clone())),
            outputs: vec![
                ("DP-1".into(), look(Some(dir.clone()))),
                ("DP-2".into(), look(Some(file.clone()))),
            ],
        };
        let targets = image_targets(&config);
        assert_eq!(targets.len(), 2);
        assert!(targets.contains(&Target::Dir { path: dir.clone(), ext: None }));
        assert!(targets.contains(&Target::File(file.clone())));

        // Um caminho que não existe (não deveria chegar aqui, mas) vira arquivo.
        let config = Config { default: look(Some(dir.join("nao-existe"))), outputs: Vec::new() };
        assert_eq!(image_targets(&config), vec![Target::File(dir.join("nao-existe"))]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stamp_changes_when_file_is_replaced() {
        let dir = std::env::temp_dir().join(format!("rime-bg-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.png");
        assert_eq!(stamp(&file), None, "arquivo ausente não tem data");
        std::fs::write(&file, b"antes").unwrap();
        let antes = stamp(&file);
        assert!(antes.is_some());
        assert_eq!(stamp(&file), antes, "sem mudança, a data é a mesma");
        std::fs::write(&file, b"depois, com outro tamanho").unwrap();
        assert_ne!(stamp(&file), antes, "substituir o arquivo muda a data ou o tamanho");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
