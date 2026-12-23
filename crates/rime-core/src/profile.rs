//! Perfis de aparência do rime-shell.
//!
//! Um perfil é um arquivo `~/.config/rime-shell/profiles/NOME.conf` com seções `[programa.secao]`,
//! que valem por cima do `.conf` do usuário de cada programa. O selecionado fica em
//! `~/.local/state/rime-shell/profile` (uma linha). Os embutidos (`compacto`, `ilhas`, `padrao`
//! e `vitrine`) são gravados na pasta na primeira execução, quando faltam.
//!
//! Perfil é só aparência: não tem cores literais, e as chaves de comando, segurança, hardware e
//! comportamento são recusadas com aviso (lista em [`RECUSADAS`]). As camadas são
//! padrão embutido → `.conf` do usuário → perfil (veja [`apply`], chamada por [`crate::load`]).

use std::fs;
use std::path::PathBuf;

use crate::conf::{Conf, DEFAULT_SOURCE, Diagnostics};
use crate::named::{self, Set};
use crate::paths;

/// Perfil usado quando não há seleção (ou quando o selecionado não existe).
pub const DEFAULT_PROFILE: &str = "padrao";

/// Perfis embutidos: (nome, texto do `.conf`).
pub const BUILTIN_PROFILES: &[(&str, &str)] = &[
    ("compacto", include_str!("../../../config/profiles/compacto.conf")),
    ("ilhas", include_str!("../../../config/profiles/ilhas.conf")),
    ("padrao", include_str!("../../../config/profiles/padrao.conf")),
    ("vitrine", include_str!("../../../config/profiles/vitrine.conf")),
];

const SET: Set = Set { noun: "perfil", default: DEFAULT_PROFILE, builtins: BUILTIN_PROFILES };

/// Programas que leem perfil (o nome do programa é o prefixo das seções).
const PROGRAMAS: &[&str] = &[
    "rime-bar",
    "rime-bg",
    "rime-calendar",
    "rime-idle",
    "rime-launcher",
    "rime-lock",
    "rime-notify",
    "rime-osd",
    "rime-power",
];

/// Programas que não aceitam perfil nenhum (todas as seções geram aviso).
const SEM_PERFIL: &[&str] = &["rime-idle"];

/// Chaves que não são aparência e não valem num perfil: (programa, seção, chaves). A seção
/// `nome.*` casa com qualquer `nome.algo`; a chave `prefixo*` casa com qualquer chave que começa
/// assim.
const RECUSADAS: &[(&str, &str, &[&str])] = &[
    // Bloqueio: o arquivo do PAM define quem pode desbloquear a sessão.
    ("rime-lock", "general", &["pam-service"]),
    // Menu de energia: comandos, atalhos, confirmação e botão inicial.
    ("rime-power", "action.*", &["command", "confirm", "key"]),
    ("rime-power", "general", &["selected", "hold-ms"]),
    // OSD: monitores, passo e se aparece (comportamento); tempo na tela.
    ("rime-osd", "brightness", &["outputs", "step", "show"]),
    ("rime-osd", "volume", &["show"]),
    ("rime-osd", "general", &["monitor", "timeout"]),
    // Barra: monitores, e os comandos e comportamentos de cada módulo.
    ("rime-bar", "bar", &["outputs"]),
    (
        "rime-bar",
        "module.*",
        &["type", "output", "scroll", "left-click", "right-click", "step", "max-volume", "interval"],
    ),
    // Notificações: tempos, fila, "não perturbe" e histórico.
    ("rime-notify", "general", &["timeout*", "dnd-critical", "pause-on-hover", "max-visible"]),
    ("rime-notify", "center", &["history"]),
    // Launcher: fecha ao perder o foco.
    ("rime-launcher", "general", &["close-on-unfocus"]),
    // Plano de fundo: troca de imagens (intervalo e ordem).
    ("rime-bg", "background", &["interval", "order"]),
    ("rime-bg", "output.*", &["interval", "order"]),
];

/// Nomes dos perfis disponíveis, ordenados: embutidos mais os `.conf` da pasta `profiles/`.
pub fn list_profiles() -> Vec<String> {
    named::list_in(&SET, paths::profiles_dir().as_deref())
}

/// Nome do perfil selecionado (sem verificar se existe). Sem seleção, vale [`DEFAULT_PROFILE`].
pub fn current_profile() -> String {
    named::current_in(&SET, paths::profile_state().as_deref())
}

/// Seleciona o perfil `name` (sem `.conf`). Erro se o nome for inválido ou o perfil não existir.
pub fn set_profile(name: &str) -> Result<(), String> {
    named::set_in(&SET, paths::profiles_dir().as_deref(), paths::profile_state().as_deref(), name)
}

/// Troca para o perfil seguinte ao atual, na ordem de [`list_profiles`], voltando ao primeiro
/// depois do último. Devolve o nome escolhido.
pub fn next_profile() -> Result<String, String> {
    named::next_in(&SET, paths::profiles_dir().as_deref(), paths::profile_state().as_deref())
}

/// Descrição do perfil (`description` da seção `[profile]`), se o perfil existir e tiver uma.
pub fn description(name: &str) -> Option<String> {
    description_in(&Locations::user(), name)
}

/// Arquivos do perfil: a pasta de perfis e o arquivo de estado. `None` quando o caminho base
/// não pode ser determinado (sem HOME).
#[derive(Debug, Clone, Default)]
struct Locations {
    dir: Option<PathBuf>,
    state: Option<PathBuf>,
}

impl Locations {
    fn user() -> Self {
        Self { dir: paths::profiles_dir(), state: paths::profile_state() }
    }
}

/// Texto do perfil `name` e a origem para as mensagens: o arquivo da pasta tem prioridade sobre o
/// embutido. Nomes inválidos não são procurados em disco.
fn text_in(loc: &Locations, name: &str) -> Option<(String, String)> {
    if !named::is_valid_name(name) {
        return None;
    }
    if let Some(dir) = &loc.dir {
        let path = dir.join(format!("{name}.conf"));
        if let Ok(text) = fs::read_to_string(&path) {
            return Some((text, path.display().to_string()));
        }
    }
    named::builtin(&SET, name).map(|text| (text.to_string(), format!("perfil embutido {name}")))
}

fn description_in(loc: &Locations, name: &str) -> Option<String> {
    let (text, source) = text_in(loc, name)?;
    let conf = Conf::parse(&text, &source, &mut Diagnostics::new("rime-core"));
    conf.get("profile", "description").map(str::to_string).filter(|d| !d.is_empty())
}

/// Aplica o perfil selecionado sobre `conf` (o `.conf` do programa, já com o padrão e o do
/// usuário). `default_conf` é o padrão embutido do programa, usado como referência de chaves.
/// Com `create`, grava os embutidos que faltam na pasta de perfis. Avisos vão para `diag`.
pub(crate) fn apply(program: &str, default_conf: &str, conf: &mut Conf, create: bool, diag: &mut Diagnostics) {
    apply_in(&Locations::user(), program, default_conf, conf, create, diag);
}

fn apply_in(loc: &Locations, program: &str, default_conf: &str, conf: &mut Conf, create: bool, diag: &mut Diagnostics) {
    if let Some(dir) = loc.dir.as_ref().filter(|_| create) {
        for (name, text) in BUILTIN_PROFILES {
            paths::write_default(&dir.join(format!("{name}.conf")), text);
        }
    }
    let name = match named::read_selected(loc.state.as_deref()) {
        None => DEFAULT_PROFILE.to_string(),
        Some(name) if text_in(loc, &name).is_some() => name,
        Some(name) => {
            let state = loc.state.as_ref().map(|p| format!("{}:1", p.display())).unwrap_or_default();
            diag.warn(format!("{state}: perfil inexistente: {name}; usando {DEFAULT_PROFILE}"));
            DEFAULT_PROFILE.to_string()
        }
    };
    let Some((text, source)) = text_in(loc, &name) else {
        return;
    };
    let profile = Conf::parse(&text, &source, diag);
    let filtered = filter(program, &profile, diag);
    let reference = Conf::parse(default_conf, DEFAULT_SOURCE, &mut Diagnostics::new(program));
    filtered.warn_unknown_against(&reference, diag);
    conf.merge(filtered);
}

/// Mantém só as seções do programa `program` (sem o prefixo), recusa as chaves que não são
/// aparência e avisa sobre seções de programas desconhecidos ou sem perfil.
fn filter(program: &str, profile: &Conf, diag: &mut Diagnostics) -> Conf {
    profile.filter_map_entries(|section, entry| {
        if section == "profile" {
            if entry.key != "description" {
                diag.warn(format!("{}: chave desconhecida em [profile]: {}", entry.origin, entry.key));
            }
            return None;
        }
        if section.is_empty() {
            diag.warn(format!("{}: chave fora de seção no perfil: {}", entry.origin, entry.key));
            return None;
        }
        let Some((prog, rest)) = section.split_once('.').filter(|(p, r)| PROGRAMAS.contains(p) && !r.is_empty()) else {
            diag.warn(format!("{}: seção desconhecida no perfil: [{section}]", entry.origin));
            return None;
        };
        if prog != program {
            return None;
        }
        if SEM_PERFIL.contains(&prog) {
            diag.warn(format!("{}: {prog} não aceita perfil: [{section}] ignorada", entry.origin));
            return None;
        }
        if recusada(prog, rest, &entry.key) {
            diag.warn(format!("{}: não é aparência, não vale no perfil: [{section}] {}", entry.origin, entry.key));
            return None;
        }
        Some(rest.to_string())
    })
}

/// A chave `key` da seção `section` de `prog` está na lista de recusadas?
fn recusada(prog: &str, section: &str, key: &str) -> bool {
    RECUSADAS.iter().any(|(p, s, keys)| *p == prog && secao_casa(s, section) && keys.iter().any(|k| chave_casa(k, key)))
}

fn secao_casa(padrao: &str, section: &str) -> bool {
    match padrao.strip_suffix(".*") {
        Some(prefixo) => section.strip_prefix(prefixo).is_some_and(|r| r.len() > 1 && r.starts_with('.')),
        None => padrao == section,
    }
}

fn chave_casa(padrao: &str, key: &str) -> bool {
    match padrao.strip_suffix('*') {
        Some(prefixo) => key.starts_with(prefixo),
        None => padrao == key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::testutil::tmpdir;

    /// Perfil no diretório `dir` (pasta e estado); `None` deixa o estado sem arquivo.
    fn loc(dir: &std::path::Path, state: Option<&str>) -> Locations {
        let state_path = dir.join("state").join("profile");
        if let Some(s) = state {
            fs::create_dir_all(state_path.parent().unwrap()).unwrap();
            fs::write(&state_path, s).unwrap();
        }
        Locations { dir: Some(dir.join("profiles")), state: Some(state_path) }
    }

    /// Monta o `Conf` de um programa como `crate::load` faz: padrão → usuário → perfil.
    fn montar(loc: &Locations, program: &str, default: &str, user: &str, diag: &mut Diagnostics) -> Conf {
        let mut conf = Conf::parse(default, DEFAULT_SOURCE, diag);
        conf.merge(Conf::parse(user, "usuario.conf", diag));
        apply_in(loc, program, default, &mut conf, true, diag);
        conf
    }

    const BAR: &str = "[bar]\nheight = 32\nbackground = background\noutputs = \"\"\n[module.*]\n* = \"\"\n[module.clock]\nformat = \"%H\"\nleft-click = \"\"\n";

    #[test]
    fn camadas_padrao_usuario_perfil() {
        let dir = tmpdir("camadas");
        let l = loc(&dir, Some("ilhas\n"));
        fs::create_dir_all(l.dir.as_ref().unwrap()).unwrap();
        fs::write(
            l.dir.as_ref().unwrap().join("ilhas.conf"),
            "[profile]\ndescription = \"x\"\n[rime-bar.bar]\nheight = 40\n[rime-notify.general]\nwidth = 1\n[rime-bar.module.clock]\nformat = \"%M\"\n",
        )
        .unwrap();
        let mut d = Diagnostics::new("teste");
        let user = "[bar]\nheight = 36\nspacing = 9\n";
        let conf = montar(&l, "rime-bar", BAR, user, &mut d);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(conf.get("bar", "height"), Some("40"), "perfil vale por cima do usuário");
        assert_eq!(conf.get("bar", "spacing"), Some("9"), "usuário vale por cima do padrão");
        assert_eq!(conf.get("bar", "background"), Some("background"), "padrão quando ninguém muda");
        assert_eq!(conf.get("module.clock", "format"), Some("%M"));
        assert_eq!(conf.get("", "width"), None, "seção de outro programa não entra");
    }

    #[test]
    fn padrao_sem_selecao_nao_muda_nada() {
        let dir = tmpdir("padrao");
        let l = loc(&dir, None);
        let mut d = Diagnostics::new("teste");
        let conf = montar(&l, "rime-bar", BAR, "", &mut d);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(conf.get("bar", "height"), Some("32"));
        // Os embutidos foram gravados na pasta, e o padrão não tem seções de aparência.
        assert!(l.dir.as_ref().unwrap().join("ilhas.conf").is_file());
    }

    #[test]
    fn perfil_selecionado_inexistente_avisa_e_usa_padrao() {
        let dir = tmpdir("inexistente");
        let l = loc(&dir, Some("nao-existe\n"));
        let mut d = Diagnostics::new("teste");
        let conf = montar(&l, "rime-bar", BAR, "", &mut d);
        assert_eq!(conf.get("bar", "height"), Some("32"));
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert!(d.messages()[0].contains("profile:1: perfil inexistente: nao-existe; usando padrao"), "{:?}", d.messages());
    }

    #[test]
    fn valor_invalido_no_perfil_cai_na_camada_anterior() {
        let dir = tmpdir("invalido");
        let l = loc(&dir, Some("ilhas"));
        fs::create_dir_all(l.dir.as_ref().unwrap()).unwrap();
        fs::write(l.dir.as_ref().unwrap().join("ilhas.conf"), "[rime-bar.bar]\nheight = alto\n").unwrap();
        let mut d = Diagnostics::new("teste");
        let conf = montar(&l, "rime-bar", BAR, "[bar]\nheight = 36\n", &mut d);
        // O leitor recusa "alto" (com aviso) e cai no valor do usuário, 36.
        let palette = crate::colors::Palette::from_conf(&Conf::default(), &mut Diagnostics::new("t"));
        let mut r = crate::reader::Reader::new(&conf, &palette, &mut d);
        assert_eq!(r.length("bar", "height", 0.0), 36.0);
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert!(d.messages()[0].contains("ilhas.conf:2"), "{:?}", d.messages());
    }

    #[test]
    fn chave_recusada_avisa_e_nao_vale() {
        let dir = tmpdir("recusada");
        let l = loc(&dir, Some("ilhas"));
        fs::create_dir_all(l.dir.as_ref().unwrap()).unwrap();
        fs::write(
            l.dir.as_ref().unwrap().join("ilhas.conf"),
            "[rime-bar.bar]\noutputs = DP-1\n[rime-bar.module.clock]\nleft-click = firefox\n[rime-bar.module.relogio]\ntype = clock\nformat = \"%H\"\n",
        )
        .unwrap();
        let mut d = Diagnostics::new("teste");
        let conf = montar(&l, "rime-bar", BAR, "", &mut d);
        assert_eq!(conf.get("bar", "outputs"), Some(""), "outputs não vale pelo perfil");
        assert_eq!(conf.get("module.clock", "left-click"), Some(""), "comando não vale pelo perfil");
        assert_eq!(conf.get("module.relogio", "type"), None);
        assert_eq!(conf.get("module.relogio", "format"), Some("%H"), "aparência vale");
        let msgs = d.messages().join("\n");
        assert_eq!(d.messages().len(), 3, "{msgs}");
        assert!(msgs.contains("ilhas.conf:2: não é aparência, não vale no perfil: [rime-bar.bar] outputs"), "{msgs}");
        assert!(msgs.contains("ilhas.conf:4: não é aparência, não vale no perfil: [rime-bar.module.clock] left-click"), "{msgs}");
        assert!(msgs.contains("ilhas.conf:6: não é aparência, não vale no perfil: [rime-bar.module.relogio] type"), "{msgs}");
    }

    #[test]
    fn recusas_por_programa_e_secao_com_curinga() {
        assert!(recusada("rime-power", "action.logout", "command"));
        assert!(recusada("rime-power", "action.logout", "key"));
        assert!(!recusada("rime-power", "action.logout", "label"));
        assert!(recusada("rime-power", "general", "hold-ms"));
        assert!(recusada("rime-power", "general", "selected"));
        assert!(!recusada("rime-power", "action", "command"), "o curinga pede algo depois do ponto");
        assert!(recusada("rime-notify", "general", "timeout-low"));
        assert!(recusada("rime-notify", "general", "dnd-critical"));
        assert!(!recusada("rime-notify", "general", "gap"));
        assert!(recusada("rime-bar", "module.audio", "step"));
        assert!(!recusada("rime-bar", "module.audio", "format"));
        assert!(recusada("rime-lock", "general", "pam-service"));
        assert!(!recusada("rime-bar", "bar", "height"));
    }

    #[test]
    fn rime_idle_nao_aceita_perfil() {
        let dir = tmpdir("idle");
        let l = loc(&dir, Some("ilhas"));
        fs::create_dir_all(l.dir.as_ref().unwrap()).unwrap();
        fs::write(l.dir.as_ref().unwrap().join("ilhas.conf"), "[rime-idle.general]\nx = 1\n").unwrap();
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse("[general]\nx = 0\n", DEFAULT_SOURCE, &mut d);
        apply_in(&l, "rime-idle", "[general]\nx = 0\n", &mut conf, false, &mut d);
        assert_eq!(conf.get("general", "x"), Some("0"));
        assert!(d.messages()[0].contains("rime-idle não aceita perfil"), "{:?}", d.messages());
    }

    #[test]
    fn secao_desconhecida_e_chave_no_lugar_errado() {
        let dir = tmpdir("desconhecida");
        let l = loc(&dir, Some("ilhas"));
        fs::create_dir_all(l.dir.as_ref().unwrap()).unwrap();
        fs::write(
            l.dir.as_ref().unwrap().join("ilhas.conf"),
            "chave = 1\n[profile]\ndescription = \"x\"\n[rime-nada.bar]\na = 1\n[bar]\nb = 2\n[rime-bar]\nc = 3\n",
        )
        .unwrap();
        let mut d = Diagnostics::new("teste");
        let _ = montar(&l, "rime-bar", BAR, "", &mut d);
        let msgs = d.messages().join("\n");
        assert!(msgs.contains("chave fora de seção"), "{msgs}");
        assert!(msgs.contains("seção desconhecida no perfil: [rime-nada.bar]"), "{msgs}");
        assert!(msgs.contains("seção desconhecida no perfil: [bar]"), "{msgs}");
        assert!(msgs.contains("seção desconhecida no perfil: [rime-bar]"), "{msgs}");
        assert_eq!(d.messages().len(), 4, "{msgs}");
    }

    #[test]
    fn descricao_e_embutidos() {
        let dir = tmpdir("descricao");
        let l = loc(&dir, None);
        assert_eq!(description_in(&l, "ilhas").as_deref(), Some("Barra flutuante com módulos em pílulas"));
        assert_eq!(description_in(&l, "padrao").as_deref(), Some("Como está nos seus .conf"));
        assert_eq!(description_in(&l, "nao-existe"), None);
        assert_eq!(description_in(&l, "../ilhas"), None);
        // Arquivo da pasta tem prioridade e nomes de embutido viram texto de lá.
        fs::create_dir_all(l.dir.as_ref().unwrap()).unwrap();
        fs::write(l.dir.as_ref().unwrap().join("ilhas.conf"), "[profile]\ndescription = \"Minha\"\n").unwrap();
        assert_eq!(description_in(&l, "ilhas").as_deref(), Some("Minha"));
    }

    #[test]
    fn perfis_embutidos_nao_tem_cor_literal() {
        for (name, text) in BUILTIN_PROFILES {
            let mut d = Diagnostics::new("teste");
            let conf = Conf::parse(text, name, &mut d);
            assert!(d.is_empty(), "{name}: {:?}", d.messages());
            for section in conf.sections() {
                for e in &section.entries {
                    let v = e.value.trim().to_ascii_lowercase();
                    assert!(!v.contains('#') && !v.starts_with("rgb"), "{name}:{} cor literal: {}", e.origin.line, e.value);
                }
            }
        }
    }

    #[test]
    fn embutidos_so_usam_chaves_que_existem_nos_padroes() {
        // Cada seção de programa de um perfil embutido tem de existir no .conf padrão dele.
        let defaults = [
            ("rime-bar", include_str!("../../rime-bar/rime-bar.conf")),
            ("rime-bg", include_str!("../../rime-bg/rime-bg.conf")),
            ("rime-calendar", include_str!("../../rime-calendar/rime-calendar.conf")),
            ("rime-launcher", include_str!("../../rime-launcher/rime-launcher.conf")),
            ("rime-lock", include_str!("../../rime-lock/rime-lock.conf")),
            ("rime-notify", include_str!("../../rime-notify/rime-notify.conf")),
            ("rime-osd", include_str!("../../rime-osd/rime-osd.conf")),
            ("rime-power", include_str!("../../rime-power/rime-power.conf")),
        ];
        for (name, text) in BUILTIN_PROFILES {
            for (prog, default) in defaults {
                let mut d = Diagnostics::new("teste");
                let mut conf = Conf::parse(default, DEFAULT_SOURCE, &mut d);
                let profile = Conf::parse(text, name, &mut d);
                let filtered = filter(prog, &profile, &mut d);
                filtered.warn_unknown_against(&Conf::parse(default, DEFAULT_SOURCE, &mut Diagnostics::new(prog)), &mut d);
                conf.merge(filtered);
                assert!(d.is_empty(), "{name} em {prog}: {:?}", d.messages());
            }
        }
    }
}
