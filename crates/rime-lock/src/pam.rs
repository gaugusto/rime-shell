//! Conferência de senha pelo PAM (libpam, ligada diretamente).
//!
//! Só a etapa `auth` é usada, como fazem os bloqueadores de tela comuns: a etapa
//! `account` recusaria o desbloqueio de quem tem a senha expirada, por exemplo, e
//! deixaria a pessoa presa na tela.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_AUTH_ERR: c_int = 7;
const PAM_MAXTRIES: c_int = 11;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_REFRESH_CRED: c_int = 0x0010;

#[repr(C)]
struct PamHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type ConvFn = unsafe extern "C" fn(c_int, *mut *const PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int;

#[repr(C)]
struct PamConv {
    conv: ConvFn,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(service: *const c_char, user: *const c_char, conv: *const PamConv, pamh: *mut *mut PamHandle) -> c_int;
    fn pam_authenticate(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_setcred(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_end(pamh: *mut PamHandle, status: c_int) -> c_int;
    fn pam_strerror(pamh: *mut PamHandle, errnum: c_int) -> *const c_char;
}

/// Resultado de uma tentativa.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Success,
    /// Senha recusada. `messages` traz os avisos do PAM (ex.: conta bloqueada pelo faillock).
    Denied { messages: Vec<String> },
    /// Falha do próprio PAM (serviço inválido, erro de módulo…).
    Error(String),
}

/// Senha que é apagada da memória ao sair de escopo.
pub struct Secret(String);

impl Secret {
    pub fn new(s: String) -> Self {
        Self(s)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Zera o conteúdo de uma `String` (o compilador não pode eliminar escritas voláteis).
pub fn wipe(s: &mut String) {
    // SAFETY: zeros são UTF-8 válido; a string é esvaziada logo depois.
    for b in unsafe { s.as_mut_vec() }.iter_mut() {
        unsafe { ptr::write_volatile(b, 0) };
    }
    s.clear();
}

/// Dados que a função de conversa recebe do PAM pelo `appdata_ptr`.
struct ConvData<'a> {
    user: &'a CStr,
    password: &'a CStr,
    messages: Vec<String>,
}

/// Procura o arquivo do serviço nos diretórios do PAM. Sem ele o PAM usa o serviço
/// `other`, que costuma recusar tudo: a tela ficaria bloqueada para sempre.
pub fn service_exists(service: &str) -> bool {
    !service.is_empty()
        && !service.contains('/')
        && ["/etc/pam.d", "/usr/lib/pam.d", "/usr/local/etc/pam.d"].iter().any(|d| Path::new(d).join(service).is_file())
}

/// Confere `password` do usuário `user` no serviço `service`. Bloqueia (o PAM pode
/// esperar alguns segundos após uma senha errada): chame fora da thread da interface.
pub fn authenticate(service: &str, user: &str, password: &Secret) -> Outcome {
    let (Ok(c_service), Ok(c_user)) = (CString::new(service), CString::new(user)) else {
        return Outcome::Error("nome de serviço ou usuário inválido".into());
    };
    let Ok(c_password) = CString::new(password.as_str()) else {
        return Outcome::Denied { messages: Vec::new() };
    };
    // A CString da senha também é apagada no fim.
    let c_password = WipeOnDrop(c_password.into_bytes_with_nul());
    let password_cstr = CStr::from_bytes_with_nul(&c_password.0).expect("terminada em nulo");

    let mut data = ConvData { user: &c_user, password: password_cstr, messages: Vec::new() };
    let conv = PamConv { conv: conversation, appdata_ptr: (&raw mut data).cast() };
    let mut handle: *mut PamHandle = ptr::null_mut();

    // SAFETY: os ponteiros apontam para dados vivos até o pam_end.
    let status = unsafe { pam_start(c_service.as_ptr(), c_user.as_ptr(), &conv, &mut handle) };
    if status != PAM_SUCCESS || handle.is_null() {
        return Outcome::Error(format!("pam_start falhou ({status})"));
    }
    let status = unsafe { pam_authenticate(handle, 0) };
    let outcome = match status {
        PAM_SUCCESS => {
            // Renova credenciais (ex.: tíquetes Kerberos); falha aqui não impede o desbloqueio.
            unsafe { pam_setcred(handle, PAM_REFRESH_CRED) };
            Outcome::Success
        }
        PAM_AUTH_ERR | PAM_MAXTRIES => Outcome::Denied { messages: std::mem::take(&mut data.messages) },
        other => {
            let text = unsafe { CStr::from_ptr(pam_strerror(handle, other)) }.to_string_lossy().into_owned();
            let mut messages = std::mem::take(&mut data.messages);
            if messages.is_empty() {
                messages.push(text);
            }
            Outcome::Error(messages.join(" "))
        }
    };
    unsafe { pam_end(handle, status) };
    outcome
}

struct WipeOnDrop(Vec<u8>);

impl Drop for WipeOnDrop {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            unsafe { ptr::write_volatile(b, 0) };
        }
    }
}

/// Função de conversa: responde a senha às perguntas sem eco e o usuário às com eco;
/// guarda as mensagens informativas e de erro para mostrar na tela.
unsafe extern "C" fn conversation(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata: *mut c_void,
) -> c_int {
    if num_msg <= 0 || msg.is_null() || resp.is_null() || appdata.is_null() {
        return PAM_CONV_ERR;
    }
    let n = num_msg as usize;
    // SAFETY: o PAM libera a resposta com free(), então ela vem do calloc.
    let replies = unsafe { libc::calloc(n, size_of::<PamResponse>()) } as *mut PamResponse;
    if replies.is_null() {
        return PAM_BUF_ERR;
    }
    let data = unsafe { &mut *(appdata as *mut ConvData) };
    for i in 0..n {
        // O Linux-PAM passa um vetor de ponteiros (`msg[i]`).
        let m = unsafe { &**msg.add(i) };
        let text = || {
            if m.msg.is_null() { String::new() } else { unsafe { CStr::from_ptr(m.msg) }.to_string_lossy().trim().to_string() }
        };
        let answer = match m.msg_style {
            PAM_PROMPT_ECHO_OFF => Some(data.password),
            PAM_PROMPT_ECHO_ON => Some(data.user),
            PAM_ERROR_MSG | PAM_TEXT_INFO => {
                let t = text();
                if !t.is_empty() {
                    data.messages.push(t);
                }
                None
            }
            _ => None,
        };
        if let Some(answer) = answer {
            let copy = unsafe { libc::strdup(answer.as_ptr()) };
            if copy.is_null() {
                free_replies(replies, n);
                return PAM_BUF_ERR;
            }
            unsafe { (*replies.add(i)).resp = copy };
        }
    }
    unsafe { *resp = replies };
    PAM_SUCCESS
}

fn free_replies(replies: *mut PamResponse, n: usize) {
    for i in 0..n {
        let r = unsafe { (*replies.add(i)).resp };
        if !r.is_null() {
            unsafe {
                let len = libc::strlen(r);
                ptr::write_bytes(r, 0, len);
                libc::free(r.cast());
            }
        }
    }
    unsafe { libc::free(replies.cast()) };
}

/// Nome do usuário atual e o nome completo (campo GECOS), se houver.
pub fn current_user() -> Option<(String, Option<String>)> {
    let uid = unsafe { libc::getuid() };
    let mut buf = vec![0 as c_char; 4096];
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut result: *mut libc::passwd = ptr::null_mut();
    // SAFETY: buffer e struct vivem durante a chamada; o resultado aponta para eles.
    let rc = unsafe { libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut result) };
    if rc != 0 || result.is_null() {
        return std::env::var("USER").ok().map(|u| (u, None));
    }
    let name = unsafe { CStr::from_ptr(pwd.pw_name) }.to_string_lossy().into_owned();
    let gecos = if pwd.pw_gecos.is_null() {
        None
    } else {
        let g = unsafe { CStr::from_ptr(pwd.pw_gecos) }.to_string_lossy().into_owned();
        g.split(',').next().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
    };
    Some((name, gecos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wipe_clears() {
        let mut s = String::from("segredo");
        wipe(&mut s);
        assert!(s.is_empty());
    }

    #[test]
    fn service_lookup() {
        assert!(!service_exists(""));
        assert!(!service_exists("../etc/passwd"));
        assert!(!service_exists("servico-que-nao-existe-rime"));
    }

    #[test]
    fn user_is_known() {
        assert!(current_user().is_some());
    }
}

#[cfg(test)]
mod pam_live {
    use super::*;

    /// Chama o PAM de verdade com um usuário inexistente (não afeta o faillock de ninguém).
    #[test]
    #[ignore = "usa o PAM do sistema"]
    fn unknown_user_is_denied() {
        let out = authenticate("login", "rime-lock-usuario-inexistente", &Secret::new("x".into()));
        eprintln!("{out:?}");
        assert_ne!(out, Outcome::Success);
    }
}
