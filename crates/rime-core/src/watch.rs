//! Avisos de mudança em arquivos e pastas, sem polling (feature `watch`).
//!
//! [`appearance_changes`] emite um item quando muda a aparência que vale para todos os programas:
//! o tema selecionado, a pasta `themes/` (um `.conf` criado, alterado ou apagado), o `colors.conf`,
//! a seleção de perfil, a pasta `profiles/` (um `.conf`) e, se dado, o `.conf` do próprio programa.
//! Escritas atômicas (arquivo temporário + rename) também disparam. Rajadas de eventos viram um
//! aviso só, após 150 ms sem novidades.
//!
//! [`paths_changes`] faz o mesmo para caminhos dados: arquivos e pastas (veja [`Target`]).
//! Diferente de [`appearance_changes`], emite um aviso logo depois de armar o observador: quem leu o
//! estado antes disso confere de novo com esse aviso, sem perder uma mudança que aconteceu no meio.
//!
//! Uso com iced (o programa recarrega a aparência ao receber o aviso):
//! ```ignore
//! iced::Subscription::run(|| rime_core::watch::appearance_changes(None)).map(|()| Message::Aparencia)
//! ```
//! O fluxo termina sozinho se o caminho base não existir (sem HOME) ou se o stream for
//! descartado. As pastas pai (`~/.config/rime-shell`, `~/.local/state/rime-shell`) são
//! criadas se faltarem, para que o inotify tenha onde observar.
//!
//! Links simbólicos: observa-se tanto o caminho como ele foi dado quanto o caminho real
//! (com os links do meio resolvidos), e um evento vale por qualquer um dos dois. Um arquivo
//! ou pasta que ainda não existe é observado pela pasta pai, se ela existir: o aviso chega
//! quando ele aparece. Uma pasta observada que some e volta é observada de novo quando a
//! pasta pai vê a criação. Um link trocado para outro destino (`ln -sfn`) é resolvido de
//! novo no evento estrutural que a troca gera, e o destino novo passa a ser observado.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use notify::event::{EventKind, ModifyKind};
use notify::{Event, RecursiveMode, Watcher};

use crate::paths;

/// Tempo sem eventos novos até emitir o aviso.
const DEBOUNCE: Duration = Duration::from_millis(150);

/// O que observar.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    /// Um arquivo (existente ou não). Conta só os eventos dele, por criação, alteração,
    /// rename ou remoção.
    File(PathBuf),
    /// Uma pasta. Conta a própria pasta (criada, removida, renomeada) e os arquivos diretos
    /// dela, criados, alterados, renomeados ou removidos. Subpastas e o conteúdo delas não
    /// contam. `ext` restringe os arquivos a uma extensão (sem o ponto, minúscula como está
    /// no disco); `None` aceita todos.
    Dir { path: PathBuf, ext: Option<&'static str> },
}

/// Stream de avisos de mudança na aparência (tema, cores, perfil e, se `conf` for dado, o `.conf`
/// do programa). Veja o módulo para o uso. Não emite aviso inicial.
pub fn appearance_changes(conf: Option<PathBuf>) -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    if let Some(targets) = Targets::user() {
        // Cria as pastas pai, como antes: sem elas não há o que observar.
        for d in targets.dirs() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut items = targets.items();
        if let Some(conf) = conf {
            items.push(Armed::new(Target::File(conf)));
        }
        std::thread::Builder::new()
            .name("rime-core-watch".into())
            .spawn(move || watch_loop(tx, items, false))
            .ok();
    }
    rx
}

/// Stream de avisos de mudança nos caminhos dados (arquivos e pastas, veja [`Target`]).
/// O primeiro item sai logo após armar o observador, mesmo sem mudança: quem confere o
/// estado antes de chamar esta função deve reconferir ao receber esse aviso. Os demais
/// saem a cada rajada de mudanças. Não cria pastas.
///
/// ```ignore
/// let targets = vec![Target::File(conf), Target::Dir { path: imagens, ext: None }];
/// iced::Subscription::run_with(targets, |t| rime_core::watch::paths_changes(t.clone()))
/// ```
pub fn paths_changes(targets: Vec<Target>) -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    let items: Vec<Armed> = targets.into_iter().map(Armed::new).collect();
    std::thread::Builder::new()
        .name("rime-core-watch".into())
        .spawn(move || watch_loop(tx, items, true))
        .ok();
    rx
}

/// Caminhos que importam para a aparência compartilhada.
#[derive(Debug, Clone)]
struct Targets {
    colors: PathBuf,
    state: PathBuf,
    themes: PathBuf,
    profile_state: PathBuf,
    profiles: PathBuf,
}

impl Targets {
    fn user() -> Option<Self> {
        Some(Self {
            colors: paths::colors_conf()?,
            state: paths::theme_state()?,
            themes: paths::themes_dir()?,
            profile_state: paths::profile_state()?,
            profiles: paths::profiles_dir()?,
        })
    }

    /// Os caminhos da aparência: o `colors.conf`, o estado do tema, os `.conf` da pasta de
    /// temas, o estado do perfil e os `.conf` da pasta de perfis. Arquivos temporários
    /// (`.swp`, `.tmp`) não contam.
    fn items(&self) -> Vec<Armed> {
        [
            Target::File(self.colors.clone()),
            Target::File(self.state.clone()),
            Target::Dir { path: self.themes.clone(), ext: Some("conf") },
            Target::File(self.profile_state.clone()),
            Target::Dir { path: self.profiles.clone(), ext: Some("conf") },
        ]
        .into_iter()
        .map(Armed::new)
        .collect()
    }

    /// Pastas pai dos caminhos (criadas se faltarem).
    fn dirs(&self) -> Vec<PathBuf> {
        [
            self.colors.parent(),
            self.state.parent(),
            Some(self.themes.as_path()),
            Some(self.profiles.as_path()),
        ]
        .into_iter()
        .flatten()
        .map(Path::to_path_buf)
        .collect()
    }
}

/// Um alvo com os nomes pelos quais ele aparece nos eventos e as pastas a observar.
#[derive(Debug)]
struct Armed {
    target: Target,
    /// Caminho absoluto como foi dado e, se for outro, o caminho real (links resolvidos).
    names: Vec<PathBuf>,
    /// Pastas a observar (sem recursão): as dos `names`, e para uma pasta também a pai dela.
    dirs: Vec<PathBuf>,
}

impl Armed {
    fn new(target: Target) -> Self {
        let (path, is_dir) = match &target {
            Target::File(p) => (p.clone(), false),
            Target::Dir { path, .. } => (path.clone(), true),
        };
        let lexical = std::path::absolute(&path).unwrap_or(path);
        let real = resolve(&lexical);
        let mut names = vec![lexical];
        if !names.contains(&real) {
            names.push(real);
        }
        let mut dirs = Vec::new();
        for name in &names {
            if is_dir {
                dirs.push(name.clone());
            }
            if let Some(parent) = name.parent() {
                dirs.push(parent.to_path_buf());
            }
        }
        dirs.sort();
        dirs.dedup();
        Self { target, names, dirs }
    }

    /// Um caminho do evento conta se for o alvo (por algum dos nomes) ou, para uma pasta,
    /// um arquivo direto dela com a extensão pedida.
    /// O caminho é um dos nomes ou uma das pastas observadas (eventos estruturais nele
    /// podem ter mudado a resolução).
    fn touches(&self, path: &Path) -> bool {
        self.names.iter().any(|n| n == path) || self.dirs.iter().any(|d| d == path)
    }

    fn concerns(&self, path: &Path) -> bool {
        if self.names.iter().any(|n| n == path) {
            return true;
        }
        match &self.target {
            Target::File(_) => false,
            Target::Dir { ext, .. } => {
                let parent_is_dir = path.parent().is_some_and(|p| self.names.iter().any(|n| n == p));
                parent_is_dir && ext.is_none_or(|e| path.extension().and_then(|x| x.to_str()) == Some(e))
            }
        }
    }
}

/// Caminho real de `p`: resolve os links; se ele (ou parte dele) não existe, resolve a parte
/// que existe e acrescenta o resto. Um link pendurado aponta para o destino previsto.
fn resolve(p: &Path) -> PathBuf {
    if let Ok(real) = p.canonicalize() {
        return real;
    }
    let mut rest = Vec::new();
    let mut cur = p;
    while let (Some(parent), Some(name)) = (cur.parent(), cur.file_name()) {
        rest.push(name.to_os_string());
        cur = parent;
        if let Ok(mut real) = cur.canonicalize() {
            for n in rest.iter().rev() {
                real.push(n);
            }
            return real;
        }
    }
    p.to_path_buf()
}

/// Só criação, remoção e alteração de conteúdo ou de nome contam. `Access` (abrir, ler,
/// fechar) fica de fora: a própria recarga abre os arquivos, e o inotify reportaria isso
/// como `IN_OPEN`; sem o filtro, cada recarga geraria outra recarga, em laço. Mudança só de
/// metadados (permissão, data) também não altera o conteúdo observado.
fn changes_content(kind: &EventKind) -> bool {
    match kind {
        EventKind::Create(_) | EventKind::Remove(_) => true,
        EventKind::Modify(ModifyKind::Metadata(_)) => false,
        EventKind::Modify(_) => true,
        EventKind::Access(_) | EventKind::Other | EventKind::Any => false,
    }
}

/// Observa as pastas dos alvos. Pastas que não existem são puladas (sem erro).
fn arm<W: Watcher>(watcher: &mut W, items: &[Armed]) {
    for dir in items.iter().flat_map(|a| a.dirs.iter()) {
        if dir.is_dir() {
            // Pasta que já estava observada: o notify só junta a máscara, sem duplicar.
            let _ = watcher.watch(dir, RecursiveMode::NonRecursive);
        }
    }
}

/// Trata um evento e diz se ele conta como mudança. Um evento estrutural (criação, remoção,
/// rename) em algum caminho observado refaz a resolução dos alvos (um link pode ter sido
/// trocado para outro destino) e arma as pastas de novo, antes do aviso. As pastas antigas
/// continuam observadas; isso só gera eventos que não contam, porque os nomes deixam de
/// bater.
fn absorb<W: Watcher>(watcher: &mut W, items: &mut [Armed], res: &notify::Result<Event>) -> bool {
    match res {
        Ok(event) => {
            let structural = matches!(event.kind, EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)));
            let touches = event.paths.iter().any(|p| items.iter().any(|a| a.touches(p)));
            if structural && touches {
                resolve_all(watcher, items);
            }
            changes_content(&event.kind) && items.iter().any(|a| event.paths.iter().any(|p| a.concerns(p)))
        }
        // Erro do próprio notify (ex.: fila de eventos cheia): pode ter havido perda; manda
        // reler tudo.
        Err(_) => {
            resolve_all(watcher, items);
            true
        }
    }
}

/// Refaz a resolução de cada alvo a partir do seu caminho dado e arma as pastas.
fn resolve_all<W: Watcher>(watcher: &mut W, items: &mut [Armed]) {
    for item in items.iter_mut() {
        *item = Armed::new(item.target.clone());
    }
    arm(watcher, items);
}

fn watch_loop(tx: UnboundedSender<()>, mut items: Vec<Armed>, initial: bool) {
    let (ev_tx, ev_rx) = mpsc::channel::<notify::Result<Event>>();
    let Ok(mut watcher) = notify::recommended_watcher(move |res| {
        let _ = ev_tx.send(res);
    }) else {
        return;
    };
    // Sem a pasta não há aviso, mas o programa segue com o estado atual.
    arm(&mut watcher, &items);
    if initial && tx.unbounded_send(()).is_err() {
        return;
    }

    loop {
        match ev_rx.recv_timeout(Duration::from_secs(1)) {
            Ok(res) => {
                if !absorb(&mut watcher, &mut items, &res) {
                    continue;
                }
                // Debounce: consome o resto da rajada até ficar em silêncio por DEBOUNCE.
                // Cada evento da rajada ainda passa por `absorb`, para re-armar as pastas.
                while let Ok(res) = ev_rx.recv_timeout(DEBOUNCE) {
                    absorb(&mut watcher, &mut items, &res);
                }
                if tx.unbounded_send(()).is_err() {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Acorda de tempos em tempos para notar que o stream foi descartado.
                if tx.is_closed() {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::testutil::tmpdir;
    use std::fs;

    /// Alvos da aparência com caminhos fictícios (só para testar o filtro, sem o disco).
    fn palette_items() -> Vec<Armed> {
        Targets {
            colors: "/c/colors.conf".into(),
            state: "/s/theme".into(),
            themes: "/c/themes".into(),
            profile_state: "/s/profile".into(),
            profiles: "/c/profiles".into(),
        }
        .items()
    }

    fn concerns(items: &[Armed], path: &str) -> bool {
        items.iter().any(|a| a.concerns(Path::new(path)))
    }

    fn event(kind: EventKind, path: &str) -> notify::Result<Event> {
        Ok(Event::new(kind).add_path(path.into()))
    }

    fn concerns_event(items: &[Armed], res: &notify::Result<Event>) -> bool {
        match res {
            Ok(e) => changes_content(&e.kind) && items.iter().any(|a| e.paths.iter().any(|p| a.concerns(p))),
            Err(_) => true,
        }
    }

    #[test]
    fn relevant_paths() {
        let t = palette_items();
        assert!(concerns(&t, "/c/colors.conf"));
        assert!(concerns(&t, "/s/theme"));
        assert!(concerns(&t, "/c/themes"));
        assert!(concerns(&t, "/c/themes/catppuccin-mocha.conf"));
        assert!(!concerns(&t, "/c/themes/notas.txt"));
        assert!(!concerns(&t, "/c/themes/sub/x.conf"));
        assert!(!concerns(&t, "/s/theme.tmp"));
        assert!(!concerns(&t, "/c/outro.conf"));
        // Perfil: a seleção e os .conf da pasta de perfis.
        assert!(concerns(&t, "/s/profile"));
        assert!(concerns(&t, "/c/profiles/ilhas.conf"));
        assert!(!concerns(&t, "/c/profiles/notas.txt"));
        assert!(!concerns(&t, "/s/profile.tmp"));
    }

    #[test]
    fn access_events_are_not_changes() {
        use notify::event::{AccessKind, AccessMode, DataChange};
        let t = palette_items();
        // Abrir, ler e fechar os arquivos observados não é mudança.
        for kind in [
            EventKind::Access(AccessKind::Open(AccessMode::Read)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Access(AccessKind::Read),
            EventKind::Any,
            EventKind::Other,
        ] {
            assert!(!concerns_event(&t, &event(kind, "/c/colors.conf")), "{kind:?} não deve contar");
        }
        // Metadados (chmod, touch) também não; conteúdo, criação, remoção e rename, sim.
        let meta = EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any));
        assert!(!concerns_event(&t, &event(meta, "/c/colors.conf")));
        let data = EventKind::Modify(ModifyKind::Data(DataChange::Content));
        assert!(concerns_event(&t, &event(data, "/c/colors.conf")));
        let rename = EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::To));
        assert!(concerns_event(&t, &event(rename, "/s/theme")));
        let create = EventKind::Create(notify::event::CreateKind::File);
        assert!(concerns_event(&t, &event(create, "/c/themes/nord.conf")));
        let remove = EventKind::Remove(notify::event::RemoveKind::File);
        assert!(concerns_event(&t, &event(remove, "/c/themes/nord.conf")));
        // Caminho irrelevante continua de fora mesmo com mudança de conteúdo.
        let create = EventKind::Create(notify::event::CreateKind::File);
        assert!(!concerns_event(&t, &event(create, "/c/outro.conf")));
    }

    #[test]
    fn reading_watched_files_sends_no_notice() {
        let dir = tmpdir("watch-read");
        let targets = Targets {
            colors: dir.join("config").join("colors.conf"),
            state: dir.join("state").join("theme"),
            themes: dir.join("config").join("themes"),
            profile_state: dir.join("state").join("profile"),
            profiles: dir.join("config").join("profiles"),
        };
        fs::create_dir_all(&targets.themes).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        fs::write(&targets.colors, "[colors]\n").unwrap();
        fs::write(&targets.state, "nord\n").unwrap();
        fs::write(targets.themes.join("nord.conf"), "[colors]\n").unwrap();

        let (tx, mut rx) = unbounded();
        let items = targets.items();
        std::thread::spawn(move || watch_loop(tx, items, false));
        std::thread::sleep(Duration::from_millis(300));

        // Lê tudo, como a recarga da paleta faz: gera só eventos de acesso.
        for _ in 0..3 {
            let _ = fs::read_to_string(&targets.colors);
            let _ = fs::read_to_string(&targets.state);
            let _ = fs::read_to_string(targets.themes.join("nord.conf"));
            let _ = fs::read_dir(&targets.themes).map(|d| d.count());
        }
        assert!(!recv_within(&mut rx, Duration::from_millis(800)), "leitura não pode gerar aviso");

        // Uma escrita de verdade continua gerando o aviso.
        fs::write(&targets.colors, "[colors]\nfg = #ffffff\n").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "escrita deve gerar aviso");
    }

    #[test]
    fn rename_into_state_file_sends_one_notice() {
        let dir = tmpdir("watch");
        let targets = Targets {
            colors: dir.join("config").join("colors.conf"),
            state: dir.join("state").join("theme"),
            themes: dir.join("config").join("themes"),
            profile_state: dir.join("state").join("profile"),
            profiles: dir.join("config").join("profiles"),
        };
        fs::create_dir_all(dir.join("state")).unwrap();
        fs::create_dir_all(&targets.themes).unwrap();
        let (tx, mut rx) = unbounded();
        let items = targets.items();
        std::thread::spawn(move || watch_loop(tx, items, false));
        // Dá tempo para o inotify ser armado antes da escrita.
        std::thread::sleep(Duration::from_millis(300));

        // Escrita atômica, como o set_theme faz.
        let tmp = targets.state.with_extension("tmp");
        fs::write(&tmp, "catppuccin-mocha\n").unwrap();
        fs::rename(&tmp, &targets.state).unwrap();

        let got = recv_within(&mut rx, Duration::from_secs(5));
        assert!(got, "o aviso deve chegar após o rename");
        // Sem novas mudanças, não chega outro aviso.
        assert!(!recv_within(&mut rx, Duration::from_millis(600)));
    }

    /// Observa `targets` e espera o aviso inicial (que sai depois de armar).
    fn start(targets: Vec<Target>) -> UnboundedReceiver<()> {
        let mut rx = paths_changes(targets);
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "aviso inicial depois de armar");
        rx
    }

    /// Escrita atômica (temporário + rename), como os editores e o set_theme fazem.
    fn atomic_write(path: &Path, content: &str) {
        let tmp = path.with_extension("tmp-escrita");
        fs::write(&tmp, content).unwrap();
        fs::rename(&tmp, path).unwrap();
    }

    #[test]
    fn file_atomic_rename_and_unrelated_files() {
        let dir = tmpdir("watch-arquivo");
        let conf = dir.join("rime-bg.conf");
        fs::write(&conf, "a\n").unwrap();
        let mut rx = start(vec![Target::File(conf.clone())]);

        // Um arquivo vizinho não conta.
        fs::write(dir.join("outro.conf"), "x\n").unwrap();
        assert!(!recv_within(&mut rx, Duration::from_millis(700)), "arquivo irrelevante não avisa");

        atomic_write(&conf, "b\n");
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "rename sobre o arquivo avisa");
        assert!(!recv_within(&mut rx, Duration::from_millis(500)), "uma rajada vira um aviso só");
    }

    #[test]
    fn perfil_selecionado_e_pasta_de_perfis_avisam() {
        // Mesmos alvos que `appearance_changes` usa para o perfil, em pastas de teste.
        let dir = tmpdir("watch-perfil");
        let state = dir.join("estado").join("profile");
        let profiles = dir.join("profiles");
        fs::create_dir_all(&profiles).unwrap();
        fs::create_dir_all(state.parent().unwrap()).unwrap();
        let mut rx = start(vec![
            Target::File(state.clone()),
            Target::Dir { path: profiles.clone(), ext: Some("conf") },
        ]);

        atomic_write(&state, "ilhas\n");
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "trocar o perfil avisa");
        drain(&mut rx);

        fs::write(profiles.join("ilhas.conf"), "[profile]\n").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "perfil novo na pasta avisa");
        drain(&mut rx);

        fs::write(profiles.join("notas.txt"), "x").unwrap();
        assert!(!recv_within(&mut rx, Duration::from_millis(700)), "arquivo que não é .conf não avisa");
    }

    #[test]
    fn file_created_later_is_seen() {
        let dir = tmpdir("watch-criado");
        let conf = dir.join("ainda-nao.conf");
        let mut rx = start(vec![Target::File(conf.clone())]);
        atomic_write(&conf, "novo\n");
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "arquivo que aparece avisa");
    }

    #[test]
    fn symlinked_file_follows_target_and_link() {
        let dir = tmpdir("watch-link-arquivo");
        let real_dir = dir.join("dotfiles");
        let conf_dir = dir.join("config");
        fs::create_dir_all(&real_dir).unwrap();
        fs::create_dir_all(&conf_dir).unwrap();
        let real = real_dir.join("rime-bg.conf");
        fs::write(&real, "a\n").unwrap();
        let link = conf_dir.join("rime-bg.conf");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut rx = start(vec![Target::File(link.clone())]);

        // Mudança no destino real (pasta que o link não observa).
        atomic_write(&real, "b\n");
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "mudança no destino avisa");
        // Mudança pelo caminho do link: o arquivo real é o mesmo.
        fs::write(&link, "c\n").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "escrita pelo link avisa");
    }

    #[test]
    fn symlinked_middle_folder_is_followed() {
        let dir = tmpdir("watch-link-pasta");
        let real_dir = dir.join("dotfiles").join("bg");
        fs::create_dir_all(&real_dir).unwrap();
        let link_dir = dir.join("config");
        std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();
        let conf = link_dir.join("rime-bg.conf");
        fs::write(real_dir.join("rime-bg.conf"), "a\n").unwrap();
        let mut rx = start(vec![Target::File(conf.clone())]);

        atomic_write(&real_dir.join("rime-bg.conf"), "b\n");
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "pasta do meio que é link avisa");
    }

    #[test]
    fn symlinked_folder_sees_new_images_in_target() {
        let dir = tmpdir("watch-link-dir");
        let real = dir.join("imagens");
        fs::create_dir_all(&real).unwrap();
        let link = dir.join("link-imagens");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut rx = start(vec![Target::Dir { path: link.clone(), ext: None }]);

        fs::write(real.join("nova.png"), b"x").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "arquivo novo no destino do link avisa");
        fs::write(link.join("outra.png"), b"x").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "arquivo novo pelo link avisa");
    }

    #[test]
    fn folder_filter_by_extension_and_subfolders() {
        let dir = tmpdir("watch-pasta-ext");
        let pasta = dir.join("temas");
        fs::create_dir_all(&pasta).unwrap();
        let mut rx = start(vec![Target::Dir { path: pasta.clone(), ext: Some("conf") }]);

        fs::write(pasta.join("notas.txt"), "x").unwrap();
        assert!(!recv_within(&mut rx, Duration::from_millis(700)), "extensão errada não avisa");
        fs::create_dir_all(pasta.join("sub")).unwrap();
        fs::write(pasta.join("sub").join("dentro.conf"), "x").unwrap();
        assert!(!recv_within(&mut rx, Duration::from_millis(700)), "subpasta não conta");
        fs::write(pasta.join("nord.conf"), "x").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "arquivo com a extensão avisa");
    }

    #[test]
    fn folder_removed_and_recreated_is_observed_again() {
        let dir = tmpdir("watch-recriada");
        let pasta = dir.join("imagens");
        fs::create_dir_all(&pasta).unwrap();
        let mut rx = start(vec![Target::Dir { path: pasta.clone(), ext: None }]);

        fs::remove_dir_all(&pasta).unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "remover a pasta avisa");
        fs::create_dir_all(&pasta).unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "criar a pasta de novo avisa");
        // O aviso da criação pode ainda estar a caminho: consome antes de mexer no conteúdo.
        drain(&mut rx);
        fs::write(pasta.join("nova.png"), b"x").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "pasta recriada volta a ser observada");
    }

    #[test]
    fn folder_created_later_is_seen() {
        let dir = tmpdir("watch-pasta-depois");
        let pasta = dir.join("depois");
        let mut rx = start(vec![Target::Dir { path: pasta.clone(), ext: None }]);
        fs::create_dir_all(&pasta).unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "pasta que aparece avisa");
        drain(&mut rx);
        fs::write(pasta.join("a.png"), b"x").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "arquivo na pasta criada depois avisa");
    }

    /// Troca um link por outro (rename sobre o link, como `ln -sfn` faz).
    fn retarget(link: &Path, to: &Path) {
        let tmp = link.with_extension("novo-link");
        let _ = fs::remove_file(&tmp);
        std::os::unix::fs::symlink(to, &tmp).unwrap();
        fs::rename(&tmp, link).unwrap();
    }

    #[test]
    fn symlink_retargeted_file_follows_new_target() {
        let dir = tmpdir("watch-link-troca-arquivo");
        let dest_a = dir.join("dest_a");
        let dest_b = dir.join("dest_b");
        let config = dir.join("config");
        for d in [&dest_a, &dest_b, &config] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(dest_a.join("x.conf"), "a\n").unwrap();
        fs::write(dest_b.join("x.conf"), "b\n").unwrap();
        let link = config.join("x.conf");
        std::os::unix::fs::symlink(dest_a.join("x.conf"), &link).unwrap();
        let mut rx = start(vec![Target::File(link.clone())]);

        retarget(&link, &dest_b.join("x.conf"));
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "trocar o link avisa");
        drain(&mut rx);

        // O destino novo é observado: a edição nele avisa.
        atomic_write(&dest_b.join("x.conf"), "b2\n");
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "edição no destino novo avisa");
        drain(&mut rx);

        // O destino antigo já não é o alvo: editá-lo não avisa.
        fs::write(dest_a.join("x.conf"), "a2\n").unwrap();
        assert!(!recv_within(&mut rx, Duration::from_millis(700)), "destino antigo não conta mais");
    }

    #[test]
    fn symlink_retargeted_folder_follows_new_target() {
        let dir = tmpdir("watch-link-troca-pasta");
        let d1 = dir.join("d1");
        let d2 = dir.join("d2");
        let config = dir.join("config");
        for d in [&d1, &d2, &config] {
            fs::create_dir_all(d).unwrap();
        }
        let link = config.join("imagens");
        std::os::unix::fs::symlink(&d1, &link).unwrap();
        let mut rx = start(vec![Target::Dir { path: link.clone(), ext: None }]);

        retarget(&link, &d2);
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "trocar o link da pasta avisa");
        drain(&mut rx);

        fs::write(d2.join("nova.png"), b"x").unwrap();
        assert!(recv_within(&mut rx, Duration::from_secs(5)), "arquivo novo na pasta de destino novo avisa");
    }

    /// Consome os avisos pendentes até ficar em silêncio por um instante.
    fn drain(rx: &mut UnboundedReceiver<()>) {
        while recv_within(rx, Duration::from_millis(400)) {}
    }

    /// Espera um aviso por até `d`; sem aviso, devolve `false`.
    fn recv_within(rx: &mut UnboundedReceiver<()>, d: Duration) -> bool {
        let start = std::time::Instant::now();
        while start.elapsed() < d {
            match rx.try_recv() {
                Ok(()) => return true,
                Err(e) if e.is_empty() => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => return false,
            }
        }
        false
    }
}
