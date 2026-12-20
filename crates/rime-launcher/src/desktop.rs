//! Leitura de arquivos .desktop (Desktop Entry Specification) e montagem da linha de comando.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct DesktopEntry {
    /// ID do arquivo (ex.: `org.gnome.Nautilus.desktop`), usado no histórico.
    pub id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub keywords: Vec<String>,
    pub exec: String,
    pub icon: Option<String>,
    pub terminal: bool,
    pub path: Option<String>,
}

impl DesktopEntry {
    /// Texto secundário usado na busca: nome genérico, palavras-chave, comentário e executável.
    pub fn search_extra(&self) -> String {
        let mut s = String::new();
        for part in [self.generic_name.as_deref(), self.comment.as_deref()].into_iter().flatten() {
            s.push_str(part);
            s.push(' ');
        }
        for kw in &self.keywords {
            s.push_str(kw);
            s.push(' ');
        }
        if let Some(bin) = split_exec(&self.exec).first() {
            s.push_str(Path::new(bin).file_name().and_then(|f| f.to_str()).unwrap_or(bin));
        }
        s
    }
}

/// Diretórios `applications` em ordem de prioridade (usuário primeiro).
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(home) = data_home {
        dirs.push(home.join("applications"));
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    for d in data_dirs.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d).join("applications"));
    }
    dirs
}

/// Carrega todos os aplicativos visíveis, respeitando a precedência dos diretórios.
pub fn load_entries() -> Vec<DesktopEntry> {
    let desktops: Vec<String> = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let locales = locale_candidates();

    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for dir in application_dirs() {
        let mut files = Vec::new();
        collect_desktop_files(&dir, &dir, &mut files);
        files.sort();
        for (id, path) in files {
            // O primeiro arquivo com um dado ID vence, mesmo que esteja oculto:
            // é assim que o usuário esconde um app do sistema.
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else { continue };
            if let Some(entry) = parse_entry(&id, &content, &locales, &desktops) {
                entries.push(entry);
            }
        }
    }
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
}

fn collect_desktop_files(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for item in read.flatten() {
        let path = item.path();
        if path.is_dir() {
            collect_desktop_files(base, &path, out);
        } else if path.extension().is_some_and(|e| e == "desktop")
            && let Ok(rel) = path.strip_prefix(base) {
                let id = rel.to_string_lossy().replace('/', "-");
                out.push((id, path));
            }
    }
}

/// Locales em ordem de preferência, ex.: `pt_BR.UTF-8` → [`pt_BR`, `pt`].
fn locale_candidates() -> Vec<String> {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let base = raw.split(['.', '@']).next().unwrap_or("");
    let mut out = Vec::new();
    if !base.is_empty() && base != "C" && base != "POSIX" {
        out.push(base.to_string());
        if let Some((lang, _)) = base.split_once('_') {
            out.push(lang.to_string());
        }
    }
    out
}

fn parse_entry(
    id: &str,
    content: &str,
    locales: &[String],
    desktops: &[String],
) -> Option<DesktopEntry> {
    // (chave, locale) → valor, apenas do grupo [Desktop Entry].
    let mut fields: Vec<(&str, Option<&str>, &str)> = Vec::new();
    let mut in_main = false;
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        let value = value.trim();
        match key.split_once('[') {
            Some((k, rest)) => fields.push((k, rest.strip_suffix(']'), value)),
            None => fields.push((key, None, value)),
        }
    }

    let get = |key: &str| -> Option<&str> {
        for loc in locales {
            if let Some((_, _, v)) = fields.iter().find(|(k, l, _)| *k == key && *l == Some(loc.as_str())) {
                return Some(v);
            }
        }
        fields.iter().find(|(k, l, _)| *k == key && l.is_none()).map(|(_, _, v)| *v)
    };
    let get_bool = |key: &str| get(key).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let get_list = |key: &str| -> Vec<String> {
        get(key)
            .map(|v| v.split(';').filter(|s| !s.is_empty()).map(unescape).collect())
            .unwrap_or_default()
    };

    if get("Type") != Some("Application") || get_bool("NoDisplay") || get_bool("Hidden") {
        return None;
    }
    let only = get_list("OnlyShowIn");
    if !only.is_empty() && !only.iter().any(|d| desktops.contains(&d.to_ascii_lowercase())) {
        return None;
    }
    let not = get_list("NotShowIn");
    if not.iter().any(|d| desktops.contains(&d.to_ascii_lowercase())) {
        return None;
    }
    if let Some(try_exec) = get("TryExec")
        && !executable_exists(&unescape(try_exec)) {
            return None;
        }

    let name = unescape(get("Name")?);
    let exec = unescape(get("Exec")?);
    if name.is_empty() || exec.is_empty() {
        return None;
    }

    Some(DesktopEntry {
        id: id.to_string(),
        name,
        generic_name: get("GenericName").map(unescape).filter(|s| !s.is_empty()),
        comment: get("Comment").map(unescape).filter(|s| !s.is_empty()),
        keywords: get_list("Keywords"),
        exec,
        icon: get("Icon").map(unescape).filter(|s| !s.is_empty()),
        terminal: get_bool("Terminal"),
        path: get("Path").map(unescape).filter(|s| !s.is_empty()),
    })
}

/// Escapes de valores string do formato (`\s`, `\n`, `\t`, `\r`, `\\`).
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(';') => out.push(';'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub fn executable_exists(name: &str) -> bool {
    if name.contains('/') {
        return Path::new(name).is_file();
    }
    env::var_os("PATH")
        .map(|paths| env::split_paths(&paths).any(|p| p.join(name).is_file()))
        .unwrap_or(false)
}

/// Divide a linha `Exec` em argumentos, tratando aspas duplas e escapes,
/// e removendo os códigos de campo (%f, %U, …). `%%` vira `%`.
pub fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut in_quotes = false;
    let mut chars = exec.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            '%' => match chars.next() {
                Some('%') => {
                    current.push('%');
                    has_token = true;
                }
                // Códigos de campo: sem arquivos/URLs para passar, então somem.
                Some(_) => {}
                None => {}
            },
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

fn terminal_command() -> Vec<String> {
    if let Ok(term) = env::var("TERMINAL") {
        let parts = split_exec(&term);
        if !parts.is_empty() {
            let mut parts = parts;
            parts.push("-e".into());
            return parts;
        }
    }
    for (bin, flag) in [
        ("xdg-terminal-exec", None),
        ("ghostty", Some("-e")),
        ("alacritty", Some("-e")),
        ("kitty", None),
        ("foot", None),
        ("wezterm", Some("start")),
        ("gnome-terminal", Some("--")),
        ("konsole", Some("-e")),
    ] {
        if executable_exists(bin) {
            let mut cmd = vec![bin.to_string()];
            if let Some(f) = flag {
                cmd.push(f.to_string());
            }
            return cmd;
        }
    }
    vec!["xterm".into(), "-e".into()]
}

/// Inicia o aplicativo desacoplado do launcher (novo grupo de processos, sem stdio).
pub fn launch(entry: &DesktopEntry) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;

    let mut argv = split_exec(&entry.exec);
    if argv.is_empty() {
        return Err(std::io::Error::other("linha Exec vazia"));
    }
    if entry.terminal {
        let mut full = terminal_command();
        full.append(&mut argv);
        argv = full;
    }

    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    if let Some(dir) = &entry.path {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_field_codes() {
        assert_eq!(split_exec("firefox %u"), vec!["firefox"]);
        assert_eq!(split_exec("code --new-window %F"), vec!["code", "--new-window"]);
        assert_eq!(split_exec("printf 100%%"), vec!["printf", "100%"]);
    }

    #[test]
    fn exec_quotes() {
        assert_eq!(
            split_exec(r#"sh -c "echo \"oi\" $HOME" x"#),
            vec!["sh", "-c", r#"echo "oi" $HOME"#, "x"]
        );
        assert_eq!(split_exec(r#""/opt/My App/bin" --x"#), vec!["/opt/My App/bin", "--x"]);
        assert_eq!(split_exec(r#"app """#), vec!["app", ""]);
    }

    #[test]
    fn parse_localized_and_filters() {
        let content = "\
[Desktop Entry]
Type=Application
Name=Files
Name[pt_BR]=Arquivos
Name[pt]=Ficheiros
Comment=Browse files
Keywords=folder;manager;
Exec=nautilus --new-window %U
Icon=org.gnome.Nautilus
OnlyShowIn=GNOME;niri;

[Desktop Action new]
Name=New Window
Exec=other
";
        let locales = vec!["pt_BR".to_string(), "pt".to_string()];
        let e = parse_entry("x.desktop", content, &locales, &["niri".into()]).unwrap();
        assert_eq!(e.name, "Arquivos");
        assert_eq!(e.exec, "nautilus --new-window %U");
        assert_eq!(e.keywords, vec!["folder", "manager"]);
        assert!(parse_entry("x.desktop", content, &locales, &["kde".into()]).is_none());
    }

    #[test]
    fn parse_hidden() {
        let c = "[Desktop Entry]\nType=Application\nName=A\nExec=a\nNoDisplay=true\n";
        assert!(parse_entry("a.desktop", c, &[], &[]).is_none());
        let c = "[Desktop Entry]\nType=Link\nName=A\nURL=x\n";
        assert!(parse_entry("a.desktop", c, &[], &[]).is_none());
    }
}
