//! Senha digitada, guardada num buffer que o programa controla do início ao fim.
//!
//! O buffer é uma página (ou mais) de memória anônima, alocada uma vez com `mmap`:
//!
//! - `mlock` impede que as páginas vão para o swap (se o limite `RLIMIT_MEMLOCK` não
//!   permitir, a tela segue bloqueada sem ele; só se registra com `RIME_LOCK_DEBUG=1`);
//! - `MADV_DONTDUMP` tira as páginas de um core dump;
//! - a alocação ocupa páginas só dela, então o `munlock` não destrava dados vizinhos;
//! - nada é copiado para outro lugar: o PAM lê a senha direto deste buffer (`as_cstr`).
//!
//! Invariante: os bytes depois do texto (até o fim da página) são sempre zero, então
//! o nulo final está sempre presente e um apagar zera de fato o que saiu.

use std::ffi::CStr;
use std::io;
use std::ptr::{self, NonNull};
use std::sync::atomic::{Ordering, compiler_fence};

use crate::app::debug;

/// Bytes de texto que a senha aceita (UTF-8), sem contar o nulo final.
pub const CAPACITY: usize = 512;

/// Senha que é zerada da memória ao sair de escopo (e ao ser limpa).
pub struct Secret {
    base: NonNull<u8>,
    /// Tamanho do mapeamento: múltiplo do tamanho da página.
    map_len: usize,
    /// Bytes de texto em uso (sem o nulo).
    len: usize,
    locked: bool,
}

// SAFETY: o mapeamento é exclusivo deste valor; o ponteiro nunca é compartilhado.
// Só precisa de `Send` para ir à thread do PAM.
unsafe impl Send for Secret {}

impl Default for Secret {
    fn default() -> Self {
        Self::new()
    }
}

impl Secret {
    /// Reserva o buffer vazio. Aborta o programa se o sistema não der a memória: sem ela
    /// não há como digitar, e a tela já está bloqueada, então o pior caso é ficar sem
    /// interface (que o README já descreve).
    pub fn new() -> Self {
        let page = page_size();
        let map_len = (CAPACITY + 1).div_ceil(page) * page;
        // SAFETY: mapeamento anônimo novo, sem arquivo; o resultado é verificado abaixo.
        let raw = unsafe {
            libc::mmap(
                ptr::null_mut(),
                map_len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if raw == libc::MAP_FAILED {
            panic!("rime-lock: sem memória para guardar a senha");
        }
        // SAFETY: `raw` é um mapeamento válido de `map_len` bytes.
        if unsafe { libc::madvise(raw, map_len, libc::MADV_DONTDUMP) } != 0 {
            debug!("madvise(MADV_DONTDUMP) da senha falhou: {}", io::Error::last_os_error());
        }
        // SAFETY: mesmo mapeamento; mlock só afeta essas páginas.
        let locked = unsafe { libc::mlock(raw, map_len) } == 0;
        if !locked {
            debug!("mlock da senha falhou (RLIMIT_MEMLOCK?): {}", io::Error::last_os_error());
        }
        Self {
            base: NonNull::new(raw.cast()).expect("mmap não devolve nulo em caso de sucesso"),
            map_len,
            len: 0,
            locked,
        }
    }

    /// Todo o mapeamento (texto, nulo e a folga, que é zero).
    fn buf(&self) -> &[u8] {
        // SAFETY: o mapeamento é nosso, vivo enquanto `self` existir, e tem `map_len` bytes.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.map_len) }
    }

    fn buf_mut(&mut self) -> &mut [u8] {
        // SAFETY: como em `buf`, com acesso exclusivo por `&mut self`.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.map_len) }
    }

    /// Acrescenta `text`. Tudo ou nada: devolve `false` e não muda nada se não couber
    /// ou se tiver um nulo (a senha não aceita, para não ser truncada em silêncio).
    pub fn push_str(&mut self, text: &str) -> bool {
        if text.contains('\0') || self.len + text.len() > CAPACITY {
            return false;
        }
        let start = self.len;
        let end = start + text.len();
        self.buf_mut()[start..end].copy_from_slice(text.as_bytes());
        self.len = end;
        true
    }

    /// Apaga o último caractere (todos os bytes dele), zerando os bytes que saem.
    /// Devolve `false` se estava vazia.
    pub fn pop_char(&mut self) -> bool {
        if self.len == 0 {
            return false;
        }
        // O início do último caractere é o byte que não é de continuação (10xxxxxx).
        let mut start = self.len - 1;
        while start > 0 && (self.buf()[start] & 0xC0) == 0x80 {
            start -= 1;
        }
        let end = self.len;
        self.len = start;
        self.wipe_range(start, end);
        true
    }

    /// Zera o buffer inteiro e volta a ficar vazia.
    pub fn clear(&mut self) {
        let map_len = self.map_len;
        self.len = 0;
        self.wipe_range(0, map_len);
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Número de caracteres (não de bytes).
    pub fn char_count(&self) -> usize {
        self.buf()[..self.len].iter().filter(|&&b| (b & 0xC0) != 0x80).count()
    }

    /// Visão da senha como C string, para o PAM, sem copiar. `None` só se houver um
    /// nulo no meio, o que `push_str` já impede.
    pub fn as_cstr(&self) -> Option<&CStr> {
        CStr::from_bytes_with_nul(&self.buf()[..=self.len]).ok()
    }

    /// Zera `start..end` com escritas voláteis.
    fn wipe_range(&mut self, start: usize, end: usize) {
        let base = self.base.as_ptr();
        for i in start..end {
            // SAFETY: `i` está dentro do mapeamento.
            unsafe { ptr::write_volatile(base.add(i), 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }

    /// Bytes do buffer inteiro, para os testes.
    #[cfg(test)]
    pub(crate) fn bytes(&self) -> &[u8] {
        self.buf()
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
        // SAFETY: mapeamento criado em `new` com este mesmo tamanho; não é mais usado.
        unsafe {
            if self.locked {
                libc::munlock(self.base.as_ptr().cast(), self.map_len);
            }
            libc::munmap(self.base.as_ptr().cast(), self.map_len);
        }
    }
}

/// Zera `len` bytes a partir de `ptr` com escritas voláteis e uma barreira, para o
/// compilador não eliminar a escrita (ex.: antes de um `free`, que ele pode tratar como
/// o fim da memória).
///
/// # Safety
/// `ptr` deve ser válido para escrita de `len` bytes.
pub unsafe fn zero_bytes(ptr: *mut u8, len: usize) {
    for i in 0..len {
        // SAFETY: o chamador garante que os `len` bytes são válidos.
        unsafe { ptr::write_volatile(ptr.add(i), 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

fn page_size() -> usize {
    // SAFETY: consulta simples ao sistema.
    let n = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if n > 0 { n as usize } else { 4096 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(s: &Secret) -> &[u8] {
        s.as_cstr().expect("sem nulo no meio").to_bytes()
    }

    #[test]
    fn push_and_cstr_match_typed_text() {
        let mut s = Secret::new();
        assert!(s.is_empty());
        assert!(s.push_str("abc"));
        assert!(s.push_str("ç"));
        assert_eq!(text_of(&s), "abcç".as_bytes());
        assert_eq!(s.as_cstr().unwrap().to_bytes_with_nul().len(), 6);
        assert_eq!(s.char_count(), 4);
        assert!(!s.is_empty());
    }

    #[test]
    fn terminator_is_always_present() {
        let mut s = Secret::new();
        assert_eq!(s.bytes()[0], 0);
        s.push_str("x");
        assert_eq!(s.bytes()[1], 0);
        s.pop_char();
        assert_eq!(s.bytes()[0], 0);
        assert!(s.as_cstr().is_some());
        s.clear();
        assert!(s.bytes().iter().all(|&b| b == 0));
    }

    #[test]
    fn backspace_zeroes_every_byte_of_multibyte_char() {
        let mut s = Secret::new();
        s.push_str("aç😀");
        assert_eq!(&s.bytes()[..7], "aç😀".as_bytes());
        assert_eq!(s.bytes()[7], 0);
        assert!(s.pop_char());
        assert_eq!(text_of(&s), "aç".as_bytes());
        assert_eq!(s.char_count(), 2);
        // Os 4 bytes do emoji (posições 3..7) ficaram zerados.
        assert!(s.bytes()[3..].iter().all(|&b| b == 0), "{:?}", &s.bytes()[..8]);
        assert!(s.pop_char());
        assert_eq!(text_of(&s), b"a");
        assert!(s.bytes()[1..].iter().all(|&b| b == 0));
        assert!(s.pop_char());
        assert!(s.is_empty());
        assert!(s.bytes().iter().all(|&b| b == 0));
    }

    #[test]
    fn backspace_on_empty_does_nothing() {
        let mut s = Secret::new();
        assert!(!s.pop_char());
        assert!(s.is_empty());
        assert_eq!(s.char_count(), 0);
        assert!(s.bytes().iter().all(|&b| b == 0));
    }

    #[test]
    fn clear_zeroes_whole_buffer() {
        let mut s = Secret::new();
        s.push_str(&"segredo".repeat(60));
        assert!(s.bytes().iter().any(|&b| b != 0));
        s.clear();
        assert!(s.is_empty());
        assert!(s.bytes().iter().all(|&b| b == 0));
        assert!(s.push_str("de novo"));
        assert_eq!(text_of(&s), b"de novo");
    }

    #[test]
    fn capacity_is_all_or_nothing() {
        let mut s = Secret::new();
        assert!(s.push_str(&"a".repeat(511)));
        assert!(!s.push_str("bb"), "não cabe: nada deve entrar");
        assert_eq!(s.char_count(), 511);
        assert!(s.push_str("b"));
        assert!(!s.push_str("c"));
        assert_eq!(s.bytes()[CAPACITY], 0);
        assert_eq!(text_of(&s).len(), CAPACITY);
        assert!(text_of(&s).ends_with(b"ab"));
    }

    #[test]
    fn capacity_counts_bytes_not_chars() {
        let mut s = Secret::new();
        // 256 ç = 512 bytes: cabe; mais um caractere de 2 bytes não cabe.
        assert!(s.push_str(&"ç".repeat(256)));
        assert!(!s.push_str("ç"));
        assert_eq!(s.char_count(), 256);
    }

    #[test]
    fn nul_is_refused_not_truncated() {
        let mut s = Secret::new();
        assert!(!s.push_str("a\0b"));
        assert!(s.is_empty());
        assert!(s.push_str("a"));
        assert!(!s.push_str("\0"));
        assert_eq!(text_of(&s), b"a");
    }

    #[test]
    fn zero_bytes_clears_range() {
        let mut v = vec![7u8; 16];
        // SAFETY: `v` tem 16 bytes válidos.
        unsafe { zero_bytes(v.as_mut_ptr(), 10) };
        assert!(v[..10].iter().all(|&b| b == 0));
        assert!(v[10..].iter().all(|&b| b == 7));
    }
}
