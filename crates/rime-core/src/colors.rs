//! Paleta de cores única do rime-shell.
//!
//! A paleta é montada em três camadas, da menor para a maior prioridade:
//! 1. padrão embutido: o tema `tokyonight-storm` do binário ([`DEFAULT_COLORS`]);
//! 2. tema selecionado: `~/.config/rime-shell/themes/NOME.conf` (veja [`crate::theme`]);
//! 3. ajustes do usuário: `~/.config/rime-shell/colors.conf`.
//!
//! Os programas não aceitam cores literais nos seus `.conf`: só nomes desta paleta.
//! Assim, trocar o tema de todo o conjunto é trocar um arquivo de estado.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::conf::{Conf, DEFAULT_SOURCE, Diagnostics};
use crate::paths;
use crate::theme;

/// Cores padrão embutidas: o tema `tokyonight-storm`. Usado como primeira camada e
/// como texto de referência dos `.conf` nos testes dos programas.
pub const DEFAULT_COLORS: &str = include_str!("../../../config/themes/tokyonight-storm.conf");

/// Modelo de `~/.config/rime-shell/colors.conf`, criado na primeira execução.
/// Todo comentado: são só os ajustes do usuário.
pub const COLORS_CONF_TEMPLATE: &str = include_str!("../../../config/colors.conf");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    pub fn from_rgba8(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// Lê uma cor literal: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `transparent`.
    pub fn parse(value: &str) -> Result<Color, String> {
        let v = value.trim().to_ascii_lowercase();
        if v == "transparent" || v == "none" {
            return Ok(Color::TRANSPARENT);
        }
        if let Some(hex) = v.strip_prefix('#') {
            let hex: String = match hex.len() {
                3 | 4 => hex.chars().flat_map(|c| [c, c]).collect(),
                6 | 8 => hex.to_string(),
                _ => return Err("cor hexadecimal inválida".into()),
            };
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "cor hexadecimal inválida".to_string());
            let a = if hex.len() == 8 { byte(6)? as f32 / 255.0 } else { 1.0 };
            return Ok(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, a));
        }
        if let Some(args) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")) {
            let args = args.strip_suffix(')').ok_or("faltou ')'")?;
            let parts: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
            if !(3..=4).contains(&parts.len()) {
                return Err("rgb() precisa de 3 ou 4 valores".into());
            }
            let num = |s: &str| s.trim_end_matches('%').parse::<f32>().map_err(|_| format!("número inválido: {s}"));
            let channel = |s: &str| -> Result<u8, String> {
                let n = num(s)?;
                let n = if s.ends_with('%') { n * 2.55 } else { n };
                Ok(n.clamp(0.0, 255.0).round() as u8)
            };
            let alpha = match parts.get(3) {
                Some(s) if s.ends_with('%') => num(s)? / 100.0,
                Some(s) => num(s)?,
                None => 1.0,
            };
            return Ok(Color::from_rgba8(channel(parts[0])?, channel(parts[1])?, channel(parts[2])?, alpha.clamp(0.0, 1.0)));
        }
        Err("cor inválida (use #rrggbb, rgb(), rgba() ou transparent)".into())
    }
}

#[cfg(feature = "iced")]
impl From<Color> for iced::Color {
    fn from(c: Color) -> Self {
        iced::Color { r: c.r, g: c.g, b: c.b, a: c.a }
    }
}

/// Cores com nome. Nomes não definidos caem no padrão embutido.
#[derive(Debug, Clone)]
pub struct Palette {
    colors: HashMap<String, Color>,
}

/// Arquivos que formam a paleta. `None` quando o caminho base não pode ser determinado.
#[derive(Debug, Clone, Default)]
struct Locations {
    themes_dir: Option<PathBuf>,
    state: Option<PathBuf>,
    colors: Option<PathBuf>,
}

impl Locations {
    fn user() -> Self {
        Self { themes_dir: paths::themes_dir(), state: paths::theme_state(), colors: paths::colors_conf() }
    }
}

/// Monta o `Conf` das três camadas (sem resolver as referências entre nomes).
fn layered(loc: &Locations, diag: &mut Diagnostics, create: bool) -> Conf {
    // Temas embutidos que faltam viram arquivos editáveis (existentes não mudam).
    if let Some(dir) = loc.themes_dir.as_ref().filter(|_| create) {
        for (name, text) in theme::BUILTIN_THEMES {
            paths::write_default(&dir.join(format!("{name}.conf")), text);
        }
    }

    // 1. padrão embutido.
    let mut conf = Conf::parse(DEFAULT_COLORS, DEFAULT_SOURCE, diag);

    // 2. tema selecionado (arquivo do usuário, ou o embutido se não houver arquivo).
    // Sem seleção, vale o padrão (que sempre existe). Com seleção inexistente, avisa e
    // mantém o padrão embutido, que já está na camada 1.
    match theme::read_selected(loc.state.as_deref()) {
        None => {
            if let Some((text, source)) = theme_layer(theme::DEFAULT_THEME, loc) {
                conf.merge(Conf::parse(&text, &source, diag));
            }
        }
        Some(name) => match theme_layer(&name, loc) {
            Some((text, source)) => conf.merge(Conf::parse(&text, &source, diag)),
            None => {
                let state = loc.state.as_ref().map(|p| format!("{}:1", p.display())).unwrap_or_default();
                diag.warn(format!("{state}: tema inexistente: {name}; usando {}", theme::DEFAULT_THEME));
            }
        },
    }

    // 3. ajustes do usuário. Se o arquivo não existe, é criado comentado.
    if let Some(path) = &loc.colors {
        match fs::read_to_string(path) {
            Ok(text) => conf.merge(Conf::parse(&text, &path.display().to_string(), diag)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if create {
                    paths::write_default(path, COLORS_CONF_TEMPLATE);
                }
            }
            Err(e) => diag.warn(format!("{}: {e}", path.display())),
        }
    }
    conf
}

/// Texto do tema `name` e a origem para as mensagens: o arquivo em `themes/` tem
/// prioridade sobre o embutido. Nomes inválidos não são procurados em disco.
fn theme_layer(name: &str, loc: &Locations) -> Option<(String, String)> {
    if !theme::is_valid_name(name) {
        return None;
    }
    if let Some(dir) = &loc.themes_dir {
        let path = dir.join(format!("{name}.conf"));
        if let Ok(text) = fs::read_to_string(&path) {
            return Some((text, path.display().to_string()));
        }
    }
    theme::builtin(name).map(|text| (text.to_string(), format!("tema embutido {name}")))
}

impl Palette {
    /// Paleta completa: padrão embutido → tema selecionado → `colors.conf`.
    /// Na primeira execução grava os temas embutidos que faltam em `themes/` e o
    /// `colors.conf` comentado. Arquivos existentes nunca são sobrescritos.
    pub fn load(diag: &mut Diagnostics) -> Self {
        Self::load_with(diag, true)
    }

    /// Como [`Palette::load`], mas sem gravar nada quando `create` é `false` (recarga em
    /// execução: só lê o que existe e usa o embutido no resto).
    pub(crate) fn load_with(diag: &mut Diagnostics, create: bool) -> Self {
        let conf = layered(&Locations::user(), diag, create);
        Self::from_conf(&conf, diag)
    }

    pub fn from_conf(conf: &Conf, diag: &mut Diagnostics) -> Self {
        let mut colors = HashMap::new();
        let Some(section) = conf.section("colors") else {
            diag.warn("colors.conf: falta a seção [colors]");
            return Self { colors };
        };
        for other in conf.sections().iter().filter(|s| s.name != "colors") {
            if let Some(e) = other.entries.first() {
                diag.warn(format!("{}: seção desconhecida em colors.conf: [{}]", e.origin, other.name));
            }
        }
        // Resolve referências entre nomes (border-focus = accent), com limite contra ciclos.
        let raw: HashMap<&str, &crate::conf::Entry> = section.entries.iter().map(|e| (e.key.as_str(), e)).collect();
        for (name, entry) in &raw {
            let mut value = entry.value.as_str();
            let mut hops = 0;
            while let Some(next) = raw.get(value.trim().to_ascii_lowercase().as_str()) {
                hops += 1;
                if hops > 16 {
                    break;
                }
                value = next.value.as_str();
            }
            if hops > 16 {
                diag.warn(format!("{}: referência circular na cor {name}", entry.origin));
                continue;
            }
            match Color::parse(value) {
                Ok(c) => {
                    colors.insert(name.to_string(), c);
                }
                Err(e) => {
                    diag.warn(format!("{}: cor {name} = {}: {e}", entry.origin, entry.value));
                    // Cor inválida do usuário: vale a da camada anterior (o padrão), se literal.
                    let mut prev = entry.previous.as_deref();
                    while let Some(p) = prev {
                        if let Ok(c) = Color::parse(&p.value) {
                            colors.insert(name.to_string(), c);
                            break;
                        }
                        prev = p.previous.as_deref();
                    }
                }
            }
        }
        Self { colors }
    }

    /// Paleta de um tema só para pré-visualização: padrão embutido → tema `name`. Não lê o
    /// `colors.conf` do usuário, não grava arquivos e não imprime avisos. `None` se o nome
    /// for inválido ou o tema não existir (nem em `themes/` nem embutido).
    pub fn preview(name: &str) -> Option<Self> {
        preview_in(&Locations::user(), name)
    }

    pub fn get(&self, name: &str) -> Option<Color> {
        self.colors.get(&name.trim().to_ascii_lowercase()).copied()
    }

    /// Nome de cor vindo do `.conf` de um programa. Só aceita nomes da paleta (ou
    /// `transparent`), para as cores continuarem num único arquivo.
    ///
    /// Opacidade: `surface 85%` (espaço entre o nome e a porcentagem, 0 a 100) multiplica o alfa
    /// da cor. `transparent` não aceita porcentagem.
    pub fn resolve(&self, name: &str) -> Result<Color, String> {
        let n = name.trim().to_ascii_lowercase();
        let (base, percent) = match n.rsplit_once(char::is_whitespace) {
            Some((base, p)) if p.ends_with('%') => (base.trim_end(), Some(p)),
            _ => (n.as_str(), None),
        };
        if let Some(p) = percent {
            let pct = p
                .trim_end_matches('%')
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("porcentagem inválida: {p} (use 0% a 100%)"))?;
            if !(0.0..=100.0).contains(&pct) {
                return Err(format!("opacidade fora de 0% a 100%: {p}"));
            }
            if base == "transparent" || base == "none" {
                return Err("transparent não aceita porcentagem".into());
            }
            let color = self.resolve(base)?;
            return Ok(color.with_alpha(color.a * pct / 100.0));
        }
        if n == "transparent" || n == "none" {
            return Ok(Color::TRANSPARENT);
        }
        if n.starts_with('#') || n.starts_with("rgb") {
            return Err("use o nome de uma cor de ~/.config/rime-shell/colors.conf, não um valor literal".into());
        }
        self.get(&n).ok_or_else(|| format!("cor não definida em colors.conf: {n}"))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.colors.keys().map(String::as_str)
    }
}

/// Paleta de pré-visualização de `name` em `loc` (veja [`Palette::preview`]).
fn preview_in(loc: &Locations, name: &str) -> Option<Palette> {
    let (text, source) = theme_layer(name, loc)?;
    let mut diag = Diagnostics::new("rime-core");
    let mut conf = Conf::parse(DEFAULT_COLORS, DEFAULT_SOURCE, &mut diag);
    conf.merge(Conf::parse(&text, &source, &mut diag));
    Some(Palette::from_conf(&conf, &mut diag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use crate::theme::testutil::tmpdir;

    #[test]
    fn preview_reads_only_the_theme() {
        let dir = tmpdir("preview");
        let themes = dir.join("themes");
        fs::create_dir_all(&themes).unwrap();
        // Tema do usuário com uma cor só: as demais vêm do padrão embutido.
        fs::write(themes.join("minha.conf"), "[colors]\naccent = #010203\n").unwrap();
        // colors.conf do usuário, que a prévia não pode usar.
        let colors = dir.join("colors.conf");
        fs::write(&colors, "[colors]\naccent = #ffffff\nbackground = #ffffff\n").unwrap();
        let loc = Locations { themes_dir: Some(themes.clone()), state: None, colors: Some(colors) };

        let p = preview_in(&loc, "minha").expect("tema do usuário");
        assert_eq!(p.get("accent"), Some(Color::from_rgba8(1, 2, 3, 1.0)));
        let mut diag = Diagnostics::new("teste");
        let default = Palette::from_conf(&Conf::parse(DEFAULT_COLORS, DEFAULT_SOURCE, &mut diag), &mut diag);
        assert_eq!(p.get("success"), default.get("success"));
        assert_ne!(p.get("background"), Some(Color::WHITE), "colors.conf não entra na prévia");

        // Temas embutidos funcionam sem arquivo em themes/.
        assert!(preview_in(&loc, "nord").is_some());
        // Nome inválido ou inexistente: None.
        assert!(preview_in(&loc, "../minha").is_none());
        assert!(preview_in(&loc, "nao-existe").is_none());
        // Nada foi gravado no disco (o colors.conf continua o mesmo).
        assert!(!themes.join("dracula.conf").exists());
    }

    fn palette(user: &str) -> (Palette, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        let mut conf = Conf::parse(DEFAULT_COLORS, "padrão", &mut d);
        conf.merge(Conf::parse(user, "user", &mut d));
        (Palette::from_conf(&conf, &mut d), d)
    }

    /// Paleta montada pelas três camadas, com os caminhos apontando para `dir`.
    fn layers(dir: &Path, state: Option<&str>, colors: Option<&str>) -> (Palette, Diagnostics) {
        let loc = Locations {
            themes_dir: Some(dir.join("themes")),
            state: Some(dir.join("state").join("theme")),
            colors: Some(dir.join("colors.conf")),
        };
        if let Some(s) = state {
            fs::create_dir_all(dir.join("state")).unwrap();
            fs::write(dir.join("state").join("theme"), s).unwrap();
        }
        if let Some(c) = colors {
            fs::write(dir.join("colors.conf"), c).unwrap();
        }
        let mut d = Diagnostics::new("teste");
        let conf = layered(&loc, &mut d, true);
        (Palette::from_conf(&conf, &mut d), d)
    }

    const STORM_BG: Color = Color { r: 0x24 as f32 / 255.0, g: 0x28 as f32 / 255.0, b: 0x3b as f32 / 255.0, a: 1.0 };
    const MOCHA_BG: Color = Color { r: 0x1e as f32 / 255.0, g: 0x1e as f32 / 255.0, b: 0x2e as f32 / 255.0, a: 1.0 };

    #[test]
    fn default_palette_is_clean() {
        let (p, d) = palette("");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(p.get("background"), Some(STORM_BG));
        // border-focus aponta para accent.
        assert_eq!(p.get("border-focus"), p.get("accent"));
        assert_eq!(p.get("overlay").unwrap().a, 0xe6 as f32 / 255.0);
    }

    #[test]
    fn user_overrides_and_extends() {
        let (p, d) = palette("[colors]\naccent = #ff0000\npurple = rgb(157 124 216)\n");
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(p.get("accent"), Some(Color::from_rgba8(255, 0, 0, 1.0)));
        assert_eq!(p.get("border-focus"), Some(Color::from_rgba8(255, 0, 0, 1.0)));
        assert!(p.get("purple").is_some());
    }

    #[test]
    fn resolve_rejects_literals() {
        let (p, _) = palette("");
        assert!(p.resolve("accent").is_ok());
        assert!(p.resolve("#ffffff").is_err());
        assert!(p.resolve("inexistente").is_err());
        assert_eq!(p.resolve("transparent").unwrap(), Color::TRANSPARENT);
    }

    #[test]
    fn invalid_user_color_keeps_default() {
        let (p, d) = palette("[colors]\nbackground = #zzzzzz\n");
        assert_eq!(d.messages().len(), 1);
        assert_eq!(p.get("background"), Some(STORM_BG));
    }

    #[test]
    fn cycles_and_bad_values() {
        let (_, d) = palette("[colors]\na = b\nb = a\nruim = #12\n");
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
    }

    #[test]
    fn every_builtin_theme_has_all_names() {
        const NAMES: [&str; 17] = [
            "background", "surface", "surface-alt", "selection", "overlay", "foreground", "foreground-dim", "muted",
            "subtle", "border", "border-focus", "accent", "accent-alt", "info", "success", "warning", "error",
        ];
        for (name, text) in theme::BUILTIN_THEMES {
            let mut d = Diagnostics::new("teste");
            let conf = Conf::parse(text, name, &mut d);
            let p = Palette::from_conf(&conf, &mut d);
            assert!(d.is_empty(), "{name}: {:?}", d.messages());
            for n in NAMES {
                assert!(p.get(n).is_some(), "{name} sem a cor {n}");
            }
        }
    }

    #[test]
    fn opacidade_multiplica_o_alfa() {
        let (p, _) = palette("");
        let base = p.resolve("background").unwrap();
        assert_eq!(p.resolve("background 85%").unwrap(), base.with_alpha(0.85));
        assert_eq!(p.resolve("background\t50%").unwrap().a, 0.5);
        assert_eq!(p.resolve("background 0%").unwrap().a, 0.0);
        assert_eq!(p.resolve("background 100%").unwrap(), base);
        assert_eq!(p.resolve("  Background 85%  ").unwrap(), base.with_alpha(0.85));
    }

    #[test]
    fn opacidade_fora_da_faixa_e_transparent_sao_erro() {
        let (p, _) = palette("");
        assert!(p.resolve("background 101%").unwrap_err().contains("fora de 0% a 100%"));
        assert!(p.resolve("background -5%").is_err());
        assert!(p.resolve("background abc%").is_err());
        assert!(p.resolve("transparent 50%").unwrap_err().contains("não aceita porcentagem"));
        assert!(p.resolve("#ffffff 50%").is_err(), "literal continua proibido, também com porcentagem");
        assert!(p.resolve("inexistente 50%").is_err());
        assert_eq!(p.resolve("transparent").unwrap(), Color::TRANSPARENT);
    }

    #[test]
    fn sem_gravar_nada_quando_create_e_falso() {
        let dir = tmpdir("sem-gravar");
        let loc = Locations {
            themes_dir: Some(dir.join("themes")),
            state: Some(dir.join("state").join("theme")),
            colors: Some(dir.join("colors.conf")),
        };
        let mut d = Diagnostics::new("teste");
        let conf = layered(&loc, &mut d, false);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(Palette::from_conf(&conf, &mut d).get("background"), Some(STORM_BG));
        assert!(!dir.join("themes").exists(), "nenhum tema gravado");
        assert!(!dir.join("colors.conf").exists(), "nenhum colors.conf criado");
    }

    #[test]
    fn no_files_uses_default_theme() {
        let dir = tmpdir("sem-arquivos");
        let (p, d) = layers(&dir, None, None);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(p.get("background"), Some(STORM_BG));
    }

    #[test]
    fn selected_theme_then_user_overrides() {
        let dir = tmpdir("camadas");
        let (p, d) = layers(&dir, Some("catppuccin-mocha\n"), Some("[colors]\naccent = #ff0000\n"));
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(p.get("background"), Some(MOCHA_BG), "tema selecionado");
        assert_eq!(p.get("accent"), Some(Color::from_rgba8(255, 0, 0, 1.0)), "colors.conf sobrepõe o tema");
        assert_eq!(p.get("border-focus"), p.get("accent"), "referência segue o valor final");
    }

    #[test]
    fn theme_file_in_themes_dir_wins_over_builtin() {
        let dir = tmpdir("arquivo-tema");
        fs::create_dir_all(dir.join("themes")).unwrap();
        fs::write(dir.join("themes").join("catppuccin-mocha.conf"), "[colors]\nbackground = #000000\n").unwrap();
        let (p, d) = layers(&dir, Some("catppuccin-mocha"), None);
        assert_eq!(p.get("background"), Some(Color::BLACK), "{:?}", d.messages());
        // Cor que o arquivo não define cai no padrão embutido.
        assert_eq!(p.get("accent"), Some(Color::from_rgba8(0x7a, 0xa2, 0xf7, 1.0)));
    }

    #[test]
    fn unknown_theme_warns_and_uses_default() {
        let dir = tmpdir("inexistente");
        let (p, d) = layers(&dir, Some("nao-existe\n"), None);
        assert_eq!(p.get("background"), Some(STORM_BG));
        assert_eq!(d.messages().len(), 1, "{:?}", d.messages());
        assert!(d.messages()[0].contains("theme:1: tema inexistente: nao-existe"), "{:?}", d.messages());
    }

    #[test]
    fn writes_missing_builtins_and_colors_template_only() {
        let dir = tmpdir("primeira-vez");
        fs::create_dir_all(dir.join("themes")).unwrap();
        fs::write(dir.join("themes").join("tokyonight-storm.conf"), "# meu\n[colors]\nerror = #ff0000\n").unwrap();
        let (_, d) = layers(&dir, None, None);
        assert!(d.is_empty(), "{:?}", d.messages());
        assert!(dir.join("themes").join("catppuccin-mocha.conf").is_file(), "tema faltante é gravado");
        let kept = fs::read_to_string(dir.join("themes").join("tokyonight-storm.conf")).unwrap();
        assert!(kept.contains("error = #ff0000"), "tema existente não é sobrescrito");
        let colors = fs::read_to_string(dir.join("colors.conf")).unwrap();
        assert_eq!(colors, COLORS_CONF_TEMPLATE);
    }

    #[test]
    fn warnings_point_to_the_right_file_and_line() {
        let dir = tmpdir("avisos");
        let (p, d) = layers(&dir, Some("catppuccin-mocha"), Some("[colors]\naccent = #zz\n"));
        assert_eq!(p.get("accent"), Some(Color::from_rgba8(0x89, 0xb4, 0xfa, 1.0)), "volta ao tema");
        let esperado = format!("{}:2", dir.join("colors.conf").display());
        assert!(d.messages().iter().any(|m| m.starts_with(&esperado)), "{:?}", d.messages());
    }
}
