//! Dados de uma notificação e tratamento do que chega pelo D-Bus (marcação, hints).

use std::collections::HashMap;

use zbus::OwnedVariant as OwnedValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

/// Imagem enviada como pixels (hint `image-data`), já convertida para RGBA.
#[derive(Clone)]
pub struct RawImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for RawImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RawImage({}x{})", self.width, self.height)
    }
}

/// De onde vem o ícone, em ordem de preferência da especificação.
#[derive(Debug, Clone)]
pub enum IconSource {
    Pixels(RawImage),
    /// Caminho de arquivo ou nome de ícone do tema.
    Named(String),
}

#[derive(Debug, Clone)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub icon: Option<IconSource>,
    /// Pares (chave, rótulo). A chave `default` é a ação do clique no popup.
    pub actions: Vec<(String, String)>,
    pub urgency: Urgency,
    /// Tempo pedido pelo app em ms: `None` = padrão do servidor, `Some(0)` = nunca expira.
    pub expire_ms: Option<u32>,
    /// Hint `x-canonical-private-synchronous` / `x-dunst-stack-tag`: notificações do mesmo
    /// app com a mesma tag se substituem (ex.: volume, brilho).
    pub stack_tag: Option<String>,
    /// Hint `resident`: não fecha ao executar uma ação.
    pub resident: bool,
    /// Hint `transient`: o app pede que a notificação não fique no histórico.
    pub transient: bool,
}

impl Notification {
    #[allow(clippy::too_many_arguments)]
    pub fn from_dbus(
        id: u32,
        app_name: String,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: &HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> Self {
        let urgency = match hint_u8(hints, "urgency") {
            Some(0) => Urgency::Low,
            Some(2) => Urgency::Critical,
            _ => Urgency::Normal,
        };
        let icon = ["image-data", "image_data"]
            .iter()
            .find_map(|k| hints.get(*k).and_then(parse_image_data))
            .map(IconSource::Pixels)
            .or_else(|| {
                ["image-path", "image_path"]
                    .iter()
                    .find_map(|k| hint_string(hints, k))
                    .or_else(|| Some(app_icon).filter(|s| !s.trim().is_empty()))
                    .map(|s| IconSource::Named(strip_file_uri(&s)))
            })
            .or_else(|| hints.get("icon_data").and_then(parse_image_data).map(IconSource::Pixels))
            .or_else(|| hint_string(hints, "desktop-entry").map(IconSource::Named));

        let actions = actions
            .chunks(2)
            .filter_map(|pair| match pair {
                [key, label] => Some((key.clone(), label.clone())),
                _ => None,
            })
            .collect();

        Self {
            id,
            app_name,
            summary: strip_markup(&summary),
            body: strip_markup(&body),
            icon,
            actions,
            urgency,
            expire_ms: if expire_timeout < 0 { None } else { Some(expire_timeout as u32) },
            stack_tag: ["x-canonical-private-synchronous", "x-dunst-stack-tag"]
                .iter()
                .find_map(|k| hint_string(hints, k)),
            resident: hint_bool(hints, "resident").unwrap_or(false),
            transient: hint_bool(hints, "transient").unwrap_or(false),
        }
    }

    /// Ação do clique no corpo do popup, se o app ofereceu uma.
    pub fn default_action(&self) -> Option<&str> {
        self.actions.iter().find(|(k, _)| k == "default").map(|(k, _)| k.as_str())
    }

    /// Ações mostradas como botões (todas menos a `default`).
    pub fn button_actions(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(k, _)| k != "default")
    }
}

fn hint_u8(hints: &HashMap<String, OwnedValue>, key: &str) -> Option<u8> {
    u8::try_from(hints.get(key)?).ok()
}

fn hint_bool(hints: &HashMap<String, OwnedValue>, key: &str) -> Option<bool> {
    bool::try_from(hints.get(key)?).ok()
}

fn hint_string(hints: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let v = hints.get(key)?;
    let s: &str = v.downcast_ref().ok()?;
    Some(s.to_string()).filter(|s| !s.trim().is_empty())
}

fn strip_file_uri(s: &str) -> String {
    match s.strip_prefix("file://") {
        Some(path) => percent_decode(path),
        None => s.to_string(),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Hint `image-data`: `(iiibiiay)` = largura, altura, bytes por linha, tem alfa,
/// bits por canal, canais, pixels. Convertido para RGBA de 8 bits.
fn parse_image_data(value: &OwnedValue) -> Option<RawImage> {
    let value = value.try_clone().ok()?;
    let (width, height, rowstride, has_alpha, bits, channels, data): (i32, i32, i32, bool, i32, i32, Vec<u8>) =
        value.try_into().ok()?;
    raw_image(width, height, rowstride, has_alpha, bits, channels, &data)
}

/// Parte pura de `image-data`: confere as dimensões e os bytes e converte para RGBA. Valores
/// malformados (rowstride não positivo, dados curtos, contas que estouram) devolvem `None`;
/// nenhuma conta usa aritmética sem verificação, para não haver pânico em debug ou release.
fn raw_image(
    width: i32,
    height: i32,
    rowstride: i32,
    has_alpha: bool,
    bits: i32,
    channels: i32,
    data: &[u8],
) -> Option<RawImage> {
    if width <= 0
        || height <= 0
        || rowstride <= 0
        || bits != 8
        || !(3..=4).contains(&channels)
        || (has_alpha && channels != 4)
    {
        return None;
    }
    let (w, h, stride, ch) = (width as usize, height as usize, rowstride as usize, channels as usize);
    let row_bytes = w.checked_mul(ch)?;
    if stride < row_bytes {
        return None;
    }
    // A última linha não tem enchimento: basta chegar até o fim dos pixels dela.
    let needed = (h - 1).checked_mul(stride)?.checked_add(row_bytes)?;
    if data.len() < needed {
        return None;
    }
    let mut rgba = Vec::with_capacity(w.checked_mul(h)?.checked_mul(4)?);
    for y in 0..h {
        let row = &data[y * stride..][..row_bytes];
        for px in row.chunks_exact(ch) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], if ch == 4 { px[3] } else { 255 }]);
        }
    }
    Some(RawImage { width: width as u32, height: height as u32, rgba })
}

/// Remove a marcação permitida pela especificação (`<b>`, `<i>`, `<u>`, `<a>`, `<img>`),
/// converte `<br>` em quebra de linha e decodifica entidades (`&amp;`, `&#39;`…).
pub fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                let mut tag = String::new();
                let mut closed = false;
                for t in chars.by_ref() {
                    if t == '>' {
                        closed = true;
                        break;
                    }
                    tag.push(t);
                }
                // `< b` (espaço depois do `<`) não é tag: é texto com sinal de menor.
                if !closed || tag.is_empty() || tag.starts_with(char::is_whitespace) {
                    // Não era uma tag: mantém o texto como veio.
                    out.push('<');
                    out.push_str(&tag);
                    if closed {
                        out.push('>');
                    }
                    continue;
                }
                let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("").to_ascii_lowercase();
                match name.as_str() {
                    "br" => out.push('\n'),
                    "img" => {
                        if let Some(alt) = attr(&tag, "alt") {
                            out.push_str(&alt);
                        }
                    }
                    "b" | "i" | "u" | "a" | "span" | "p" => {}
                    // Tag desconhecida: provavelmente texto com '<' literal.
                    _ => {
                        out.push('<');
                        out.push_str(&tag);
                        out.push('>');
                    }
                }
            }
            '&' => {
                let mut entity = String::new();
                while let Some(&n) = chars.peek() {
                    if n == ';' || entity.len() > 8 || n.is_whitespace() {
                        break;
                    }
                    entity.push(n);
                    chars.next();
                }
                let decoded = if chars.peek() == Some(&';') {
                    match entity.as_str() {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        "nbsp" => Some('\u{a0}'),
                        e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
                        e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
                        _ => None,
                    }
                } else {
                    None
                };
                match decoded {
                    Some(ch) => {
                        chars.next();
                        out.push(ch);
                    }
                    None => {
                        out.push('&');
                        out.push_str(&entity);
                    }
                }
            }
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let pos = tag.find(&format!("{name}="))?;
    let rest = &tag[pos + name.len() + 1..];
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        rest[1..].split(quote).next().map(String::from)
    } else {
        rest.split_whitespace().next().map(String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::{Structure, Variant as Value};

    #[test]
    fn markup() {
        assert_eq!(strip_markup("<b>Oi</b> &amp; <i>tchau</i>"), "Oi & tchau");
        assert_eq!(strip_markup("linha 1<br/>linha 2"), "linha 1\nlinha 2");
        assert_eq!(strip_markup("a < b e c > d"), "a < b e c > d");
        assert_eq!(strip_markup("<a href=\"x\">link</a> &#39;x&#39; &#x41;"), "link 'x' A");
        assert_eq!(strip_markup("<img src=\"a.png\" alt=\"[foto]\"/>"), "[foto]");
        assert_eq!(strip_markup("R&D ;)"), "R&D ;)");
    }

    #[test]
    fn hints_and_actions() {
        let mut hints = HashMap::new();
        hints.insert("urgency".to_string(), OwnedValue::from(2u8));
        hints.insert("x-dunst-stack-tag".to_string(), OwnedValue::try_from(Value::from("volume")).unwrap());
        let n = Notification::from_dbus(
            7,
            "app".into(),
            "file:///tmp/meu%20icone.png".into(),
            "Título".into(),
            "Corpo".into(),
            vec!["default".into(), "Abrir".into(), "reply".into(), "Responder".into(), "sobra".into()],
            &hints,
            -1,
        );
        assert_eq!(n.urgency, Urgency::Critical);
        assert_eq!(n.expire_ms, None);
        assert_eq!(n.stack_tag.as_deref(), Some("volume"));
        assert_eq!(n.default_action(), Some("default"));
        assert_eq!(n.button_actions().count(), 1);
        assert!(matches!(n.icon, Some(IconSource::Named(ref p)) if p == "/tmp/meu icone.png"));
    }

    #[test]
    fn image_data_rgb_to_rgba() {
        // 2x1, RGB, rowstride 8 (com preenchimento).
        let data: Vec<u8> = vec![255, 0, 0, 0, 255, 0, 9, 9];
        let s = Structure::from((2i32, 1i32, 8i32, false, 8i32, 3i32, data));
        let v = OwnedValue::try_from(Value::Structure(s)).unwrap();
        let img = parse_image_data(&v).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(img.rgba, vec![255, 0, 0, 255, 0, 255, 0, 255]);
    }

    /// Monta o `Variant` de `image-data` como o D-Bus entrega.
    fn image_variant(width: i32, height: i32, rowstride: i32, alpha: bool, channels: i32, data: Vec<u8>) -> OwnedValue {
        let s = Structure::from((width, height, rowstride, alpha, 8i32, channels, data));
        OwnedValue::try_from(Value::Structure(s)).unwrap()
    }

    #[test]
    fn image_data_rowstride_negativo_nao_entra_em_panico() {
        // Caso reproduzido: rowstride -1 virava usize gigante e estourava o slice.
        let v = image_variant(2, 2, -1, false, 3, vec![0; 12]);
        assert!(parse_image_data(&v).is_none());
        assert!(raw_image(2, 2, 0, false, 8, 3, &[0; 12]).is_none());
        assert!(raw_image(2, 2, i32::MIN, false, 8, 3, &[0; 12]).is_none());
    }

    #[test]
    fn image_data_dados_malformados() {
        // Dimensões enormes com dados curtos: as contas estouram, mas não podem dar pânico.
        assert!(raw_image(i32::MAX, i32::MAX, i32::MAX, false, 8, 3, &[0; 12]).is_none());
        assert!(raw_image(i32::MAX, i32::MAX, 3, false, 8, 3, &[0; 12]).is_none());
        assert!(raw_image(1, i32::MAX, i32::MAX, false, 8, 3, &[0; 12]).is_none());
        // Um byte a menos que o necessário (2 linhas de 6 bytes, rowstride 6 = 12 bytes).
        assert!(raw_image(2, 2, 6, false, 8, 3, &[0; 11]).is_none());
        assert!(raw_image(2, 2, 6, false, 8, 3, &[0; 12]).is_some());
        // Dimensões ou canais inválidos.
        assert!(raw_image(0, 2, 6, false, 8, 3, &[0; 12]).is_none());
        assert!(raw_image(2, 2, 6, false, 16, 3, &[0; 12]).is_none());
        assert!(raw_image(2, 2, 6, true, 8, 3, &[0; 12]).is_none());
    }

    #[test]
    fn image_data_enchimento_de_linha() {
        // 2x2 RGB com rowstride 8: cada linha tem 2 bytes de enchimento, menos a última.
        let data = vec![1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12];
        let img = raw_image(2, 2, 8, false, 8, 3, &data).unwrap();
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(
            img.rgba,
            vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );
        // Com o enchimento também na última linha, os bytes a mais são ignorados.
        let mut padded = data.clone();
        padded.extend([0, 0]);
        assert_eq!(raw_image(2, 2, 8, false, 8, 3, &padded).unwrap().rgba, img.rgba);
    }

    #[test]
    fn image_data_rgba_pelo_variant() {
        // 2x1 RGBA, rowstride 8, com alfa.
        let v = image_variant(2, 1, 8, true, 4, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let img = parse_image_data(&v).unwrap();
        assert_eq!(img.rgba, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        // Canais sem alfa de verdade: 3 canais com `alpha = true` é recusado.
        assert!(parse_image_data(&image_variant(2, 1, 6, true, 3, vec![0; 6])).is_none());
    }
}
