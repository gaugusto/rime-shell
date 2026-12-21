//! Aviso de mudança de tema e de cores, sem polling (feature `watch`).
//!
//! [`palette_changes`] emite um item quando muda o arquivo de tema selecionado, a pasta
//! `themes/` (um `.conf` criado, alterado ou apagado) ou o `colors.conf`. Escritas atômicas
//! (arquivo temporário + rename) também disparam. Rajadas de eventos viram um aviso só,
//! após 150 ms sem novidades.
//!
//! Uso com iced (o programa recarrega a paleta ao receber o aviso):
//! ```ignore
//! iced::Subscription::run(rime_core::watch::palette_changes).map(|()| Message::Cores)
//! ```
//! O fluxo termina sozinho se o caminho base não existir (sem HOME) ou se o stream for
//! descartado. As pastas pai (`~/.config/rime-shell`, `~/.local/state/rime-shell`) são
//! criadas se faltarem, para que o inotify tenha onde observar.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use notify::event::{EventKind, ModifyKind};
use notify::{Event, RecursiveMode, Watcher};

use crate::paths;

/// Tempo sem eventos novos até emitir o aviso.
const DEBOUNCE: Duration = Duration::from_millis(150);

/// Stream de avisos de mudança na paleta. Veja o módulo para o uso.
pub fn palette_changes() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    if let Some(targets) = Targets::user() {
        std::thread::Builder::new()
            .name("rime-core-watch".into())
            .spawn(move || watch_loop(tx, targets))
            .ok();
    }
    rx
}

/// Caminhos que importam para a paleta.
#[derive(Debug, Clone)]
struct Targets {
    colors: PathBuf,
    state: PathBuf,
    themes: PathBuf,
}

impl Targets {
    fn user() -> Option<Self> {
        Some(Self { colors: paths::colors_conf()?, state: paths::theme_state()?, themes: paths::themes_dir()? })
    }

    /// Um evento é relevante se toca o estado, o `colors.conf`, a pasta de temas ou um
    /// `NOME.conf` dentro dela. Arquivos temporários (`.swp`, `.tmp`) não contam.
    fn relevant(&self, path: &Path) -> bool {
        path == self.colors
            || path == self.state
            || path == self.themes
            || (path.parent() == Some(self.themes.as_path()) && path.extension().is_some_and(|e| e == "conf"))
    }

    /// Um evento conta se for mudança de conteúdo ou de existência em um dos caminhos
    /// relevantes (veja [`changes_content`]).
    fn concerns(&self, event: &Event) -> bool {
        changes_content(&event.kind) && event.paths.iter().any(|p| self.relevant(p))
    }

    /// Pastas a observar, criadas se faltarem.
    fn dirs(&self) -> Vec<PathBuf> {
        let config = self.colors.parent().map(Path::to_path_buf);
        let state = self.state.parent().map(Path::to_path_buf);
        let mut dirs = vec![self.themes.clone()];
        dirs.extend(config);
        dirs.extend(state);
        for d in &dirs {
            let _ = std::fs::create_dir_all(d);
        }
        dirs
    }
}

/// Só criação, remoção e alteração de conteúdo ou de nome contam. `Access` (abrir, ler,
/// fechar) fica de fora: a própria recarga abre os arquivos, e o inotify reportaria isso
/// como `IN_OPEN`; sem o filtro, cada recarga geraria outra recarga, em laço. Mudança só de
/// metadados (permissão, data) também não altera a paleta.
fn changes_content(kind: &EventKind) -> bool {
    match kind {
        EventKind::Create(_) | EventKind::Remove(_) => true,
        EventKind::Modify(ModifyKind::Metadata(_)) => false,
        EventKind::Modify(_) => true,
        EventKind::Access(_) | EventKind::Other | EventKind::Any => false,
    }
}

fn watch_loop(tx: UnboundedSender<()>, targets: Targets) {
    let (ev_tx, ev_rx) = mpsc::channel::<notify::Result<Event>>();
    let Ok(mut watcher) = notify::recommended_watcher(move |res| {
        let _ = ev_tx.send(res);
    }) else {
        return;
    };
    for dir in targets.dirs() {
        // Sem a pasta não há aviso, mas o programa segue com a paleta atual.
        let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
    }

    loop {
        match ev_rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Ok(event)) if targets.concerns(&event) => {
                // Debounce: consome o resto da rajada até ficar em silêncio por DEBOUNCE.
                while ev_rx.recv_timeout(DEBOUNCE).is_ok() {}
                if tx.unbounded_send(()).is_err() {
                    return;
                }
            }
            Ok(_) => {}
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

    #[test]
    fn relevant_paths() {
        let t = Targets { colors: "/c/colors.conf".into(), state: "/s/theme".into(), themes: "/c/themes".into() };
        assert!(t.relevant(Path::new("/c/colors.conf")));
        assert!(t.relevant(Path::new("/s/theme")));
        assert!(t.relevant(Path::new("/c/themes")));
        assert!(t.relevant(Path::new("/c/themes/catppuccin-mocha.conf")));
        assert!(!t.relevant(Path::new("/c/themes/notas.txt")));
        assert!(!t.relevant(Path::new("/c/themes/sub/x.conf")));
        assert!(!t.relevant(Path::new("/s/theme.tmp")));
        assert!(!t.relevant(Path::new("/c/outro.conf")));
    }

    #[test]
    fn access_events_are_not_changes() {
        use notify::event::{AccessKind, AccessMode, DataChange};
        let t = Targets { colors: "/c/colors.conf".into(), state: "/s/theme".into(), themes: "/c/themes".into() };
        let on = |kind: EventKind, path: &str| Event::new(kind).add_path(path.into());
        // Abrir, ler e fechar os arquivos observados não é mudança.
        for kind in [
            EventKind::Access(AccessKind::Open(AccessMode::Read)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Access(AccessKind::Read),
            EventKind::Any,
            EventKind::Other,
        ] {
            assert!(!t.concerns(&on(kind, "/c/colors.conf")), "{kind:?} não deve contar");
        }
        // Metadados (chmod, touch) também não; conteúdo, criação, remoção e rename, sim.
        assert!(!t.concerns(&on(EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any)), "/c/colors.conf")));
        assert!(t.concerns(&on(EventKind::Modify(ModifyKind::Data(DataChange::Content)), "/c/colors.conf")));
        assert!(t.concerns(&on(EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::To)), "/s/theme")));
        assert!(t.concerns(&on(EventKind::Create(notify::event::CreateKind::File), "/c/themes/nord.conf")));
        assert!(t.concerns(&on(EventKind::Remove(notify::event::RemoveKind::File), "/c/themes/nord.conf")));
        // Caminho irrelevante continua de fora mesmo com mudança de conteúdo.
        assert!(!t.concerns(&on(EventKind::Create(notify::event::CreateKind::File), "/c/outro.conf")));
    }

    #[test]
    fn reading_watched_files_sends_no_notice() {
        let dir = tmpdir("watch-read");
        let targets = Targets {
            colors: dir.join("config").join("colors.conf"),
            state: dir.join("state").join("theme"),
            themes: dir.join("config").join("themes"),
        };
        fs::create_dir_all(&targets.themes).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        fs::write(&targets.colors, "[colors]\n").unwrap();
        fs::write(&targets.state, "nord\n").unwrap();
        fs::write(targets.themes.join("nord.conf"), "[colors]\n").unwrap();

        let (tx, mut rx) = unbounded();
        let thread_targets = targets.clone();
        std::thread::spawn(move || watch_loop(tx, thread_targets));
        std::thread::sleep(Duration::from_millis(300));

        // Lê tudo, como a recarga da paleta faz: gera só eventos de acesso.
        for _ in 0..3 {
            let _ = fs::read_to_string(&targets.colors);
            let _ = fs::read_to_string(&targets.state);
            let _ = fs::read_to_string(targets.themes.join("nord.conf"));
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
        };
        let (tx, mut rx) = unbounded();
        let thread_targets = targets.clone();
        std::thread::spawn(move || watch_loop(tx, thread_targets));
        // Dá tempo para o inotify ser armado antes da escrita.
        std::thread::sleep(Duration::from_millis(300));

        // Escrita atômica, como o set_theme faz.
        fs::create_dir_all(&targets.themes).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        let tmp = targets.state.with_extension("tmp");
        fs::write(&tmp, "catppuccin-mocha\n").unwrap();
        fs::rename(&tmp, &targets.state).unwrap();

        let got = recv_within(&mut rx, Duration::from_secs(5));
        assert!(got, "o aviso deve chegar após o rename");
        // Sem novas mudanças, não chega outro aviso.
        assert!(!recv_within(&mut rx, Duration::from_millis(600)));
    }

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
