//! `--daemonize`: o comando só termina quando a sessão já está bloqueada.
//!
//! O processo se divide logo no início, quando ainda tem uma única thread (dividir um
//! processo com várias threads, como o iced depois de iniciado, não é seguro). O filho
//! bloqueia a tela; o pai espera num pipe e sai com 0 quando o filho avisa que o
//! compositor confirmou o bloqueio, ou com 1 se o filho morrer antes disso.
//!
//! Útil antes de suspender: quem chama (ex.: o `[before-sleep]` do rime-idle) só libera
//! a suspensão quando a tela já está coberta.

use std::ffi::c_int;
use std::io;

/// Lado do filho: avisa o pai uma única vez.
pub struct Notifier(c_int);

impl Notifier {
    pub fn notify(self) {
        let byte = b'1';
        // SAFETY: fd do pipe, aberto e só deste lado.
        unsafe {
            libc::write(self.0, (&raw const byte).cast(), 1);
        }
        // O Drop fecha o fd.
    }
}

impl Drop for Notifier {
    fn drop(&mut self) {
        unsafe { libc::close(self.0) };
    }
}

/// Divide o processo. Devolve o `Notifier` no filho; o pai nunca volta desta função.
pub fn daemonize() -> io::Result<Notifier> {
    let mut fds = [0 as c_int; 2];
    // SAFETY: chamadas POSIX com argumentos válidos; o processo tem uma única thread.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let [read_fd, write_fd] = fds;
    match unsafe { libc::fork() } {
        -1 => Err(io::Error::last_os_error()),
        0 => {
            unsafe {
                libc::close(read_fd);
                // Nova sessão: fechar o terminal não derruba a tela de bloqueio.
                libc::setsid();
                let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY);
                if null >= 0 {
                    libc::dup2(null, 0);
                    libc::close(null);
                }
            }
            Ok(Notifier(write_fd))
        }
        _child => {
            unsafe { libc::close(write_fd) };
            let mut byte = 0u8;
            let n = loop {
                let n = unsafe { libc::read(read_fd, (&raw mut byte).cast(), 1) };
                if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break n;
            };
            std::process::exit(if n == 1 && byte == b'1' { 0 } else { 1 });
        }
    }
}
