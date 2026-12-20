//! Imagem que o rime-bg está mostrando em cada monitor.
//!
//! O rime-bg grava `~/.local/state/rime-bg/current` com uma linha por monitor
//! (`NOME\t/caminho/absoluto`, em ordem de nome) e outros programas, como o rime-lock,
//! leem esse arquivo para usar o mesmo plano de fundo.
//!
//! O rime-bg também grava `~/.local/state/rime-bg/lock.rgba`: a imagem do primeiro
//! monitor já decodificada e no tamanho da tela (RGBA cru). O rime-lock a lê de uma vez
//! antes de abrir as superfícies, para o fundo aparecer junto com o resto. O cabeçalho
//! guarda o caminho, a data de modificação e o tamanho do arquivo de origem; se algum
//! deles não bater com o arquivo atual, a cópia é ignorada.

use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use std::sync::atomic::{AtomicBool, Ordering};

/// Programa dono do arquivo de estado.
const PROGRAM: &str = "rime-bg";

/// Evita repetir o mesmo aviso de erro de gravação a cada troca de imagem.
static WARNED: AtomicBool = AtomicBool::new(false);

/// `~/.local/state/rime-bg/current`.
pub fn current_file() -> Option<PathBuf> {
    crate::paths::state_dir(PROGRAM).map(|d| d.join("current"))
}

/// Grava a imagem de cada monitor (pares monitor, caminho). Só reescreve o arquivo se o
/// conteúdo mudou. Erros de E/S geram um aviso na saída de erro (uma vez só).
pub fn write_current(entries: &[(String, PathBuf)]) {
    let Some(path) = current_file() else { return };
    if let Err(e) = write_to(&path, entries)
        && !WARNED.swap(true, Ordering::Relaxed)
    {
        eprintln!("{PROGRAM}: não foi possível gravar {}: {e}", path.display());
    }
}

/// Lê a imagem de cada monitor gravada pelo rime-bg. Arquivo ausente ou ilegível dá
/// uma lista vazia.
pub fn read_current() -> Vec<(String, PathBuf)> {
    current_file().map(|p| read_from(&p)).unwrap_or_default()
}

/// Interpreta o conteúdo do arquivo, ignorando linhas vazias ou malformadas.
pub fn parse_current(text: &str) -> Vec<(String, PathBuf)> {
    text.lines()
        .filter_map(|line| {
            let (name, path) = line.split_once('\t')?;
            let (name, path) = (name.trim(), path.trim());
            if name.is_empty() || path.is_empty() {
                return None;
            }
            Some((name.to_string(), PathBuf::from(path)))
        })
        .collect()
}

fn format_current(entries: &[(String, PathBuf)]) -> String {
    let mut sorted: Vec<_> = entries.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    sorted
        .into_iter()
        .map(|(name, path)| {
            let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            format!("{name}\t{}\n", path.display())
        })
        .collect()
}

fn write_to(path: &Path, entries: &[(String, PathBuf)]) -> io::Result<()> {
    let content = format_current(entries);
    if fs::read_to_string(path).is_ok_and(|old| old == content) {
        return Ok(());
    }
    let dir = path.parent().ok_or_else(|| io::Error::other("caminho sem pasta"))?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

fn read_from(path: &Path) -> Vec<(String, PathBuf)> {
    fs::read_to_string(path).map(|t| parse_current(&t)).unwrap_or_default()
}

/// Início de `lock.rgba` (identifica o formato e a versão).
const LOCK_MAGIC: &[u8; 8] = b"RIMEBG1\n";

/// Maior caminho aceito no cabeçalho (evita alocar à toa num arquivo corrompido).
const MAX_PATH_LEN: u32 = 64 * 1024;

/// `~/.local/state/rime-bg/lock.rgba`.
pub fn lock_cache_file() -> Option<PathBuf> {
    crate::paths::state_dir(PROGRAM).map(|d| d.join("lock.rgba"))
}

/// Grava a cópia pronta de `source` (`rgba` com `width * height * 4` bytes), de forma
/// atômica.
pub fn write_lock_cache(source: &Path, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    let cache = lock_cache_file().ok_or_else(|| io::Error::other("pasta de estado desconhecida"))?;
    write_lock_cache_to(&cache, source, width, height, rgba)
}

/// Lê a cópia pronta de `source`, se ela ainda corresponde ao arquivo atual. Devolve
/// largura, altura e os bytes RGBA.
pub fn read_lock_cache(source: &Path) -> Option<(u32, u32, Vec<u8>)> {
    read_lock_cache_from(&lock_cache_file()?, source)
}

/// Data de modificação (segundos, nanossegundos) e tamanho do arquivo.
fn source_stamp(source: &Path) -> io::Result<(u64, u32, u64)> {
    let meta = fs::metadata(source)?;
    let mtime = meta.modified()?.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    Ok((mtime.as_secs(), mtime.subsec_nanos(), meta.len()))
}

fn write_lock_cache_to(cache: &Path, source: &Path, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    let expected = width as u64 * height as u64 * 4;
    if rgba.len() as u64 != expected {
        return Err(io::Error::other(format!("{} bytes para {width}x{height}", rgba.len())));
    }
    let (secs, nanos, len) = source_stamp(source)?;
    let source_bytes = source.as_os_str().as_bytes();
    let source_len = u32::try_from(source_bytes.len())
        .ok()
        .filter(|&n| n <= MAX_PATH_LEN)
        .ok_or_else(|| io::Error::other("caminho longo demais"))?;
    let dir = cache.parent().ok_or_else(|| io::Error::other("caminho sem pasta"))?;
    fs::create_dir_all(dir)?;
    let name = cache.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut out = BufWriter::new(fs::File::create(&tmp)?);
        out.write_all(LOCK_MAGIC)?;
        out.write_all(&source_len.to_le_bytes())?;
        out.write_all(source_bytes)?;
        out.write_all(&secs.to_le_bytes())?;
        out.write_all(&nanos.to_le_bytes())?;
        out.write_all(&len.to_le_bytes())?;
        out.write_all(&width.to_le_bytes())?;
        out.write_all(&height.to_le_bytes())?;
        out.write_all(rgba)?;
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        fs::rename(&tmp, cache)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn read_lock_cache_from(cache: &Path, source: &Path) -> Option<(u32, u32, Vec<u8>)> {
    fn u32_from(r: &mut impl Read) -> Option<u32> {
        let mut b = [0; 4];
        r.read_exact(&mut b).ok()?;
        Some(u32::from_le_bytes(b))
    }
    fn u64_from(r: &mut impl Read) -> Option<u64> {
        let mut b = [0; 8];
        r.read_exact(&mut b).ok()?;
        Some(u64::from_le_bytes(b))
    }
    let (secs, nanos, len) = source_stamp(source).ok()?;
    let mut file = fs::File::open(cache).ok()?;
    let total = file.metadata().ok()?.len();
    let mut r = io::BufReader::new(&mut file);
    let mut magic = [0; 8];
    r.read_exact(&mut magic).ok()?;
    if &magic != LOCK_MAGIC {
        return None;
    }
    let path_len = u32_from(&mut r)?;
    if path_len > MAX_PATH_LEN {
        return None;
    }
    let mut path = vec![0; path_len as usize];
    r.read_exact(&mut path).ok()?;
    if path != source.as_os_str().as_bytes() {
        return None;
    }
    if u64_from(&mut r)? != secs || u32_from(&mut r)? != nanos || u64_from(&mut r)? != len {
        return None;
    }
    let width = u32_from(&mut r)?;
    let height = u32_from(&mut r)?;
    let data_len = width as u64 * height as u64 * 4;
    let header_len = 8 + 4 + path_len as u64 + 8 + 4 + 8 + 4 + 4;
    if total != header_len + data_len {
        return None;
    }
    let mut rgba = vec![0; usize::try_from(data_len).ok()?];
    r.read_exact(&mut rgba).ok()?;
    Some((width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ignores_malformed_lines() {
        let text = "DP-2\t/img/b.png\n\nsem-tab\n\t/so/caminho\nDP-1\t\nDP-1\t/img/a.png\n";
        assert_eq!(
            parse_current(text),
            vec![("DP-2".into(), PathBuf::from("/img/b.png")), ("DP-1".into(), PathBuf::from("/img/a.png"))]
        );
    }

    #[test]
    fn write_then_read_round_trip() {
        let dir = std::env::temp_dir().join(format!("rime-core-wallpaper-{}", std::process::id()));
        let path = dir.join("sub").join("current");
        let entries = vec![("DP-2".to_string(), PathBuf::from("/img/b.png")), ("DP-1".into(), "/img/a.png".into())];
        write_to(&path, &entries).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "DP-1\t/img/a.png\nDP-2\t/img/b.png\n");
        assert_eq!(
            read_from(&path),
            vec![("DP-1".into(), PathBuf::from("/img/a.png")), ("DP-2".into(), PathBuf::from("/img/b.png"))]
        );
        // Sem imagem nenhuma, o arquivo fica vazio.
        write_to(&path, &[]).unwrap();
        assert!(read_from(&path).is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        assert!(read_from(&dir.join("nao-existe")).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_cache_round_trip_and_invalidation() {
        let dir = std::env::temp_dir().join(format!("rime-core-lock-cache-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("origem.png");
        let cache = dir.join("estado").join("lock.rgba");
        fs::write(&source, b"imagem original").unwrap();
        let rgba: Vec<u8> = (0..2 * 3 * 4).map(|i| i as u8).collect();

        write_lock_cache_to(&cache, &source, 2, 3, &rgba).unwrap();
        assert_eq!(read_lock_cache_from(&cache, &source), Some((2, 3, rgba.clone())));

        // Outro caminho de origem não serve.
        let other = dir.join("outra.png");
        fs::write(&other, b"imagem original").unwrap();
        assert_eq!(read_lock_cache_from(&cache, &other), None);

        // Dados com tamanho errado são recusados na gravação.
        assert!(write_lock_cache_to(&cache, &source, 3, 3, &rgba).is_err());
        assert_eq!(read_lock_cache_from(&cache, &source), Some((2, 3, rgba.clone())));

        // Arquivo truncado.
        let full = fs::read(&cache).unwrap();
        fs::write(&cache, &full[..full.len() - 1]).unwrap();
        assert_eq!(read_lock_cache_from(&cache, &source), None);
        fs::write(&cache, &full[..10]).unwrap();
        assert_eq!(read_lock_cache_from(&cache, &source), None);

        // Origem modificada (outro conteúdo e tamanho).
        write_lock_cache_to(&cache, &source, 2, 3, &rgba).unwrap();
        fs::write(&source, b"imagem nova, maior que a original").unwrap();
        assert_eq!(read_lock_cache_from(&cache, &source), None);

        // Origem ausente.
        fs::remove_file(&source).unwrap();
        assert_eq!(read_lock_cache_from(&cache, &source), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
