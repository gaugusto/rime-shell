//! Formato `.conf` do rime-shell: seções INI com `chave = valor`.
//!
//! ```conf
//! # comentário (também ; no início da linha)
//! [window]
//! width = 640
//! font = "Inter"          # aspas são opcionais e removidas
//! command = "notify-send "oi mundo""   # aspas dentro de aspas: as de fora são removidas
//! command = "/opt/meu app/x" --arg "b" # não envolto por um par: fica como está
//!
//! [row.selected]          # seções podem ter pontos no nome
//! background = selection
//! ```
//!
//! Chaves antes de qualquer seção ficam na seção vazia `""`. Comentários no fim da linha
//! precisam de um espaço antes do `#` (para não cortar cores como `#1a1b26`).
//!
//! Aspas: um valor entre aspas (`"` ou `'`) perde o par externo, a não ser que a primeira
//! aspa interna do mesmo tipo (sem `\` antes) feche um trecho que começou no início do
//! valor. Isso acontece quando ela vem depois de algo que não é espaço e antes de espaço,
//! vírgula ou operador do shell (`; | & ) < >`). Nesse caso o valor é uma sequência de
//! trechos entre aspas e fica intacto. Dentro de aspas, `#` só começa comentário se
//! estiver fora delas.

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
        self.set_entry(section, Entry { key, value, origin, previous: None });
    }

    /// Põe `entry` na seção. Se a chave já existir, o valor antigo vai para o fim da cadeia de
    /// `previous` da nova entrada (assim o valor de uma camada anterior sempre sobra como fallback).
    fn set_entry(&mut self, section: &str, entry: Entry) {
        let idx = match self.sections.iter().position(|s| s.name == section) {
            Some(i) => i,
            None => {
                self.sections.push(Section { name: section.to_string(), entries: Vec::new() });
                self.sections.len() - 1
            }
        };
        let entries = &mut self.sections[idx].entries;
        match entries.iter_mut().find(|e| e.key == entry.key) {
            Some(slot) => {
                let old = std::mem::replace(slot, entry);
                push_tail(slot, old);
            }
            None => entries.push(entry),
        }
    }

    /// Aplica `other` por cima deste. As cadeias de valores anteriores de `other` (por exemplo,
    /// várias linhas da mesma chave num perfil) são mantidas, e o valor deste vira o último da cadeia.
    pub fn merge(&mut self, other: Conf) {
        for section in other.sections {
            for e in section.entries {
                self.set_entry(&section.name, e);
            }
        }
    }

    /// Novo `Conf` só com as entradas que `f` aceita. `f` recebe a seção e a entrada e devolve o
    /// nome da seção no resultado (`None` descarta a entrada). Origens (`arquivo:linha`) são mantidas.
    pub fn filter_map_entries(&self, mut f: impl FnMut(&str, &Entry) -> Option<String>) -> Conf {
        let mut out = Conf::default();
        for section in &self.sections {
            for e in &section.entries {
                if let Some(name) = f(&section.name, e) {
                    out.set(&name, e.key.clone(), e.value.clone(), e.origin.clone());
                }
            }
        }
        out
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

/// Anexa `old` no fim da cadeia de `previous` de `e`.
fn push_tail(e: &mut Entry, old: Entry) {
    match e.previous.as_mut() {
        Some(prev) => push_tail(prev, old),
        None => e.previous = Some(Box::new(old)),
    }
}

/// Diz se a aspa na posição `i` de `s` fecha um trecho entre aspas: vem depois de algo que
/// não é espaço e antes de espaço, vírgula, operador do shell (`; | & ) < >`) ou do fim do
/// texto. Usada por [`unquote`].
fn fecha_trecho(s: &str, i: usize) -> bool {
    let antes = s[..i].chars().next_back();
    let depois = s[i + 1..].chars().next();
    antes.is_some_and(|c| !c.is_whitespace())
        && depois.is_none_or(|c| c.is_whitespace() || matches!(c, ',' | ';' | '|' | '&' | ')' | '<' | '>'))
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

/// Tira as aspas externas do valor. Se a primeira aspa interna do mesmo tipo (ignorando as
/// escapadas com `\`) já fecha um trecho aberto no início, o valor não está envolto por um
/// par único (`"/opt/meu app/x" --arg "b"`): devolve-o intacto.
fn unquote(value: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(q).and_then(|v| v.strip_suffix(q)) {
            let primeira = inner.char_indices().find(|&(i, c)| c == q && !inner[..i].ends_with('\\'));
            if let Some((i, _)) = primeira {
                // `inner` começa no byte 1 de `value` (a aspa de abertura tem um byte).
                if fecha_trecho(value, i + 1) {
                    return value;
                }
            }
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

    fn valor(linha: &str) -> Option<String> {
        let (c, _) = parse(&format!("[s]\n{linha}\n"));
        c.get("s", "k").map(str::to_string)
    }

    #[test]
    fn aspas_externas_de_um_par_saem() {
        assert_eq!(valor("k = \"Inter\"").as_deref(), Some("Inter"));
        assert_eq!(valor("k = 'Inter'").as_deref(), Some("Inter"));
        assert_eq!(valor("k = \"\"").as_deref(), Some(""));
        assert_eq!(valor("k = \"a b\"").as_deref(), Some("a b"));
        assert_eq!(valor("k = \"A # B\"").as_deref(), Some("A # B"));
        assert_eq!(valor("k = \"{index}\"").as_deref(), Some("{index}"));
        assert_eq!(valor("k = \"%a %d %b  %H:%M\"").as_deref(), Some("%a %d %b  %H:%M"));
        assert_eq!(valor("k = sem aspas").as_deref(), Some("sem aspas"));
    }

    #[test]
    fn aspas_dentro_de_aspas_continuam_iguais() {
        // a primeira aspa interna vem depois de espaço: não fecha, então o par externo sai
        assert_eq!(valor("k = \"notify-send \"oi mundo\"\"").as_deref(), Some("notify-send \"oi mundo\""));
        assert_eq!(valor("k = \"sh -c \"x\"\"").as_deref(), Some("sh -c \"x\""));
        assert_eq!(valor("k = \"a \"b c\" d\"").as_deref(), Some("a \"b c\" d"));
        // primeira aspa interna não fecha (seguida de letra): par externo sai
        assert_eq!(valor("k = \"--nome=\"foo\"\"").as_deref(), Some("--nome=\"foo\""));
        // aspa escapada não conta
        assert_eq!(valor("k = \"a \\\"b\\\" c\"").as_deref(), Some("a \\\"b\\\" c"));
        // o par de aspas simples também
        assert_eq!(valor("k = 'it''s'").as_deref(), Some("it''s"));
    }

    #[test]
    fn varios_trechos_entre_aspas_ficam_intactos() {
        assert_eq!(valor("k = \"/opt/meu app/x\" --arg \"b\"").as_deref(), Some("\"/opt/meu app/x\" --arg \"b\""));
        assert_eq!(valor("k = \"/opt/x\"; \"y\"").as_deref(), Some("\"/opt/x\"; \"y\""));
        assert_eq!(valor("k = \"a\"|\"b\"").as_deref(), Some("\"a\"|\"b\""));
        assert_eq!(valor("k = \"a\" & \"b\"").as_deref(), Some("\"a\" & \"b\""));
        assert_eq!(valor("k = \"x\"<\"y\"").as_deref(), Some("\"x\"<\"y\""));
        assert_eq!(valor("k = \"(a\")\"").as_deref(), Some("\"(a\")\""));
        // vírgula: a regra vale também para `"a","b"` (não há lista com aspas no projeto)
        assert_eq!(valor("k = \"DP-1\",\"DP-2\"").as_deref(), Some("\"DP-1\",\"DP-2\""));
        // a primeira aspa interna vem logo depois da de abertura: `"" --x "b"` fecha o trecho vazio
        assert_eq!(valor("k = \"\" --x \"b\"").as_deref(), Some("\"\" --x \"b\""));
        // aspas simples seguem a mesma regra
        assert_eq!(valor("k = '/opt/meu app/x' --arg 'b'").as_deref(), Some("'/opt/meu app/x' --arg 'b'"));
        // com comentário no fim, o comentário sai e os trechos ficam
        assert_eq!(valor("k = \"/opt/x\" --arg \"b\"  # fim").as_deref(), Some("\"/opt/x\" --arg \"b\""));
    }

    #[test]
    fn comentarios_com_aspas_e_jogo_de_hash() {
        // `#` dentro de um par de aspas não corta a linha
        assert_eq!(valor("k = \"notify-send oi # x\"  # comentário").as_deref(), Some("notify-send oi # x"));
        assert_eq!(valor("k = \"/opt/x\" --arg \"b # c\"  # fim").as_deref(), Some("\"/opt/x\" --arg \"b # c\""));
        // espaço no fim ou só espaço dentro das aspas: o comentário continua sendo cortado
        assert_eq!(valor("k = \"%H:%M \"  # nota").as_deref(), Some("%H:%M "));
        assert_eq!(valor("k = \"%H:%M \"").as_deref(), Some("%H:%M "));
        assert_eq!(valor("k = \" \" # espaço").as_deref(), Some(" "));
        assert_eq!(valor("k = \" \"").as_deref(), Some(" "));
        assert_eq!(valor("k = \" | \"  # sep").as_deref(), Some(" | "));
        assert_eq!(valor("k = \" | \"").as_deref(), Some(" | "));
        assert_eq!(valor("k = \" a \"").as_deref(), Some(" a "));
        assert_eq!(valor("k = \"a \" \"b\"").as_deref(), Some("a \" \"b"));
        assert_eq!(valor("k = \"a # b\" # fim").as_deref(), Some("a # b"));
        // `#` fora de aspas sem espaço antes não é comentário (cores)
        assert_eq!(valor("k = #1a1b26").as_deref(), Some("#1a1b26"));
        assert_eq!(valor("k = \"#1a1b26\"  # cor").as_deref(), Some("#1a1b26"));
        // linha que começa com # é comentário inteiro
        assert_eq!(valor("# k = \"x\""), None);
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
