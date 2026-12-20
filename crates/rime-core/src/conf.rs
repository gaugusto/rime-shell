//! Formato `.conf` do rime-shell: seções INI com `chave = valor`.
//!
//! ```conf
//! # comentário (também ; no início da linha)
//! [window]
//! width = 640
//! font = "Inter"          # aspas são opcionais e removidas
//!
//! [row.selected]          # seções podem ter pontos no nome
//! background = selection
//! ```
//!
//! Chaves antes de qualquer seção ficam na seção vazia `""`. Comentários no fim da linha
//! precisam de um espaço antes do `#` (para não cortar cores como `#1a1b26`).

use std::fmt;
use std::fs;
use std::path::Path;

/// Mensagens de configuração (avisos), impressas na saída de erro com o nome do programa.
#[derive(Debug)]
pub struct Diagnostics {
    program: String,
    messages: Vec<String>,
}

impl Diagnostics {
    pub fn new(program: &str) -> Self {
        Self { program: program.to_string(), messages: Vec::new() }
    }

    pub fn warn(&mut self, message: impl Into<String>) {
        self.messages.push(message.into());
    }

    pub fn messages(&self) -> &[String] {
        &self.messages
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Imprime e limpa os avisos acumulados.
    pub fn flush(&mut self) {
        for m in self.messages.drain(..) {
            eprintln!("{}: {m}", self.program);
        }
    }
}

/// Nome da origem dos valores do `.conf` embutido no programa (veja [`Origin::is_default`]).
pub const DEFAULT_SOURCE: &str = "padrão embutido";

/// Origem de um valor, para mensagens de erro úteis (`arquivo:linha`).
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub source: String,
    pub line: usize,
}

impl Origin {
    /// O valor veio do padrão embutido (e não do arquivo do usuário).
    pub fn is_default(&self) -> bool {
        self.source == DEFAULT_SOURCE
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.source, self.line)
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub key: String,
    pub value: String,
    pub origin: Origin,
    /// Valor da camada anterior (ex.: o padrão embutido), usado se este for inválido.
    pub previous: Option<Box<Entry>>,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub name: String,
    pub entries: Vec<Entry>,
}

/// Arquivo `.conf` lido. Camadas posteriores sobrescrevem chaves das anteriores.
#[derive(Debug, Clone, Default)]
pub struct Conf {
    sections: Vec<Section>,
}

impl Conf {
    /// Lê um texto `.conf`. Linhas inválidas geram avisos e são ignoradas.
    pub fn parse(text: &str, source: &str, diag: &mut Diagnostics) -> Self {
        let mut conf = Conf::default();
        let mut current = String::new();
        for (i, raw) in text.lines().enumerate() {
            let origin = Origin { source: source.to_string(), line: i + 1 };
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix('[') {
                match rest.strip_suffix(']') {
                    Some(name) if !name.trim().is_empty() => current = name.trim().to_ascii_lowercase(),
                    _ => diag.warn(format!("{origin}: cabeçalho de seção inválido: {line}")),
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                diag.warn(format!("{origin}: esperava `chave = valor`: {line}"));
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            if key.is_empty() {
                diag.warn(format!("{origin}: chave vazia"));
                continue;
            }
            conf.set(&current, key, unquote(value.trim()).to_string(), origin);
        }
        conf
    }

    /// Padrão embutido + arquivo do usuário (se existir). Com `create_missing`, um arquivo
    /// ausente é criado com o texto padrão.
    pub fn load_layered(default: &str, path: Option<&Path>, create_missing: bool, diag: &mut Diagnostics) -> Self {
        let mut conf = Conf::parse(default, DEFAULT_SOURCE, diag);
        if let Some(path) = path {
            match fs::read_to_string(path) {
                Ok(text) => {
                    let user = Conf::parse(&text, &path.display().to_string(), diag);
                    user.warn_unknown_against(&conf, diag);
                    conf.merge(user);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && create_missing => {
                    crate::paths::write_default(path, default);
                }
                Err(e) => diag.warn(format!("{}: {e}", path.display())),
            }
        }
        conf
    }

    fn set(&mut self, section: &str, key: String, value: String, origin: Origin) {
        let idx = match self.sections.iter().position(|s| s.name == section) {
            Some(i) => i,
            None => {
                self.sections.push(Section { name: section.to_string(), entries: Vec::new() });
                self.sections.len() - 1
            }
        };
        let entries = &mut self.sections[idx].entries;
        match entries.iter_mut().find(|e| e.key == key) {
            Some(e) => {
                let old = std::mem::replace(e, Entry { key, value, origin, previous: None });
                e.previous = Some(Box::new(old));
            }
            None => entries.push(Entry { key, value, origin, previous: None }),
        }
    }

    /// Aplica `other` por cima deste.
    pub fn merge(&mut self, other: Conf) {
        for section in other.sections {
            for e in section.entries {
                self.set(&section.name, e.key, e.value, e.origin);
            }
            // (camadas anteriores de `other` não são preservadas: ele vem de um único arquivo)
        }
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn entry(&self, section: &str, key: &str) -> Option<&Entry> {
        self.section(section)?.entries.iter().find(|e| e.key == key)
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.entry(section, key).map(|e| e.value.as_str())
    }

    /// Lê e converte um valor. Se for inválido, avisa e tenta o valor da camada anterior
    /// (o padrão embutido); devolve `None` se faltar ou se nenhuma camada for válida.
    pub fn parse_with<T>(
        &self,
        section: &str,
        key: &str,
        diag: &mut Diagnostics,
        parse: impl Fn(&str) -> Result<T, String>,
    ) -> Option<T> {
        let mut entry = self.entry(section, key);
        while let Some(e) = entry {
            match parse(&e.value) {
                Ok(v) => return Some(v),
                Err(err) => {
                    diag.warn(format!("{}: [{section}] {key} = {}: {err}", e.origin, e.value));
                    entry = e.previous.as_deref();
                }
            }
        }
        None
    }

    /// Avisa sobre seções e chaves que não existem em `reference` (o `.conf` padrão do
    /// programa): quase sempre é erro de digitação. Uma seção `nome.*` no padrão aceita
    /// qualquer `nome.algo`, e a chave `*` aceita qualquer chave naquela seção.
    pub fn warn_unknown_against(&self, reference: &Conf, diag: &mut Diagnostics) {
        for section in &self.sections {
            let refs: Vec<&Section> = reference
                .sections
                .iter()
                .filter(|r| {
                    r.name == section.name
                        || r.name.strip_suffix(".*").is_some_and(|prefix| {
                            section.name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('.'))
                        })
                })
                .collect();
            if refs.is_empty() {
                if let Some(e) = section.entries.first() {
                    diag.warn(format!("{}: seção desconhecida: [{}]", e.origin, section.name));
                }
                continue;
            }
            for e in &section.entries {
                let known = refs.iter().any(|r| r.entries.iter().any(|k| k.key == e.key || k.key == "*"));
                if !known {
                    diag.warn(format!("{}: chave desconhecida em [{}]: {}", e.origin, section.name, e.key));
                }
            }
        }
    }
}

/// Remove comentários: linhas iniciadas por `#`/`;`, ou ` # `/` ; ` (com espaço antes e
/// depois, ou no fim da linha) fora de aspas. Assim `#1a1b26` nunca vira comentário.
fn strip_comment(line: &str) -> &str {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') || trimmed.starts_with(';') {
        return "";
    }
    let mut in_quotes = false;
    let mut prev_space = false;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '#' | ';' if !in_quotes && prev_space => {
                let next_is_space = chars.peek().is_none_or(|(_, n)| n.is_whitespace());
                if next_is_space {
                    return &line[..i];
                }
            }
            _ => {}
        }
        prev_space = c.is_whitespace();
    }
    line
}

fn unquote(value: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(q).and_then(|v| v.strip_suffix(q)) {
            return inner;
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> (Conf, Diagnostics) {
        let mut d = Diagnostics::new("teste");
        (Conf::parse(text, "t.conf", &mut d), d)
    }

    #[test]
    fn sections_comments_quotes() {
        let (c, d) = parse(
            "top = 1\n# comentário\n[Window]\nwidth = 640 # fim de linha\ncolor = #1a1b26   # cor com comentário\nfont = \"A # B\"\n; outro\n[row.selected]\nbackground=selection ;\n",
        );
        assert!(d.is_empty(), "{:?}", d.messages());
        assert_eq!(c.get("", "top"), Some("1"));
        assert_eq!(c.get("window", "width"), Some("640"));
        assert_eq!(c.get("window", "color"), Some("#1a1b26"));
        assert_eq!(c.get("window", "font"), Some("A # B"));
        assert_eq!(c.get("row.selected", "background"), Some("selection"));
    }

    #[test]
    fn invalid_value_falls_back_to_previous_layer() {
        let (mut a, _) = parse("[w]\nwidth = 640\n");
        let (b, _) = parse("[w]\nwidth = largo\n");
        a.merge(b);
        let mut d = Diagnostics::new("t");
        let w = a.parse_with("w", "width", &mut d, |v| v.parse::<u32>().map_err(|e| e.to_string()));
        assert_eq!(w, Some(640));
        assert_eq!(d.messages().len(), 1);
    }

    #[test]
    fn invalid_lines_warn() {
        let (_, d) = parse("[ok]\nsem igual\n[]\n = x\n");
        assert_eq!(d.messages().len(), 3, "{:?}", d.messages());
        assert!(d.messages()[0].starts_with("t.conf:2:"));
    }

    #[test]
    fn merge_overrides() {
        let (mut a, _) = parse("[w]\nx = 1\ny = 2\n");
        let (b, _) = parse("[w]\nx = 9\n[z]\nk = v\n");
        a.merge(b);
        assert_eq!(a.get("w", "x"), Some("9"));
        assert_eq!(a.get("w", "y"), Some("2"));
        assert_eq!(a.entry("w", "x").unwrap().origin.line, 2);
        assert_eq!(a.get("z", "k"), Some("v"));
    }

    #[test]
    fn unknown_keys() {
        let (reference, _) = parse("[w]\nx = 1\n[module.*]\n* = x\n[timeout.*]\nafter = 1\n");
        let (c, mut d) = parse(
            "[w]\nx = 1\ntypo = 2\n[nada]\na = 1\n[module.clock]\nqualquer = 1\n[timeout.lock]\nafter = 2\nbefore = 3\n[module]\nk = 1\n",
        );
        c.warn_unknown_against(&reference, &mut d);
        // typo, [nada], before, [module] (sem sufixo não casa com module.*)
        assert_eq!(d.messages().len(), 4, "{:?}", d.messages());
    }
}
