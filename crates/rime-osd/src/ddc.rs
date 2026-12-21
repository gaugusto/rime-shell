//! DDC/CI sobre o barramento i2c do monitor (`/dev/i2c-N`): leitura e escrita de controles VCP
//! (aqui, só a luminância, código 0x10).
//!
//! Parte pura (pacotes, checksum, interpretação da resposta, contas de porcentagem) com testes;
//! a parte de I/O abre o barramento, seleciona o endereço 0x37 pelo ioctl `I2C_SLAVE` e troca
//! os pacotes com `read`/`write`. Os tempos seguem o padrão: ≈40 ms entre o pedido e a leitura
//! da resposta, ≈50 ms entre comandos.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::thread::sleep;
use std::time::Duration;

/// Endereço de 7 bits do controle DDC/CI do monitor.
pub const DDC_ADDR: u16 = 0x37;
/// Endereço de 7 bits da EDID (o mesmo barramento tem a EDID em 0x50).
pub const EDID_ADDR: u16 = 0x50;
/// Código VCP da luminância (brilho).
pub const VCP_LUMINANCE: u8 = 0x10;

/// Endereço de escrita do monitor (0x37 << 1): entra no checksum de todo pacote enviado.
const DEST: u8 = 0x6E;
/// Endereço de origem do host nos pacotes enviados.
const HOST: u8 = 0x51;
/// Valor com que o checksum da resposta é XORado: o checksum cobre o endereço do host (0x50),
/// não o do monitor. Conferido em monitores reais (LG e Samsung via NVIDIA).
const REPLY_SEED: u8 = 0x50;
/// Tamanho da resposta a "Get VCP Feature": origem, comprimento, opcode, resultado, código,
/// tipo, máximo (2), atual (2) e checksum.
const GET_REPLY_LEN: usize = 11;
/// Tempo entre escrever o pedido e ler a resposta.
pub const SETTLE: Duration = Duration::from_millis(40);
/// Tempo entre dois comandos ao mesmo monitor.
pub const GAP: Duration = Duration::from_millis(50);
/// Leituras de um Get VCP antes de desistir (o checksum às vezes vem errado).
const GET_TRIES: usize = 3;
/// `I2C_SLAVE` de `<linux/i2c-dev.h>`: escolhe o endereço do escravo do barramento.
const I2C_SLAVE: libc::c_ulong = 0x0703;

/// Valor de um controle VCP: atual e máximo, na escala do próprio monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vcp {
    pub current: u16,
    pub max: u16,
}

/// XOR de todos os bytes.
fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |acc, b| acc ^ b)
}

/// Pedido "Get VCP Feature" (0x01) para o código `code`.
pub fn get_vcp_request(code: u8) -> [u8; 5] {
    let mut frame = [HOST, 0x82, 0x01, code, 0];
    frame[4] = DEST ^ xor(&frame[..4]);
    frame
}

/// Pedido "Set VCP Feature" (0x03) com o valor de 16 bits `value`.
pub fn set_vcp_request(code: u8, value: u16) -> [u8; 7] {
    let [hi, lo] = value.to_be_bytes();
    let mut frame = [HOST, 0x84, 0x03, code, hi, lo, 0];
    frame[6] = DEST ^ xor(&frame[..6]);
    frame
}

/// Interpreta a resposta ao Get VCP do código `code`: confere comprimento, opcode, resultado,
/// código e checksum (XOR de todos os bytes, inclusive o checksum, dá [`REPLY_SEED`]).
pub fn parse_get_vcp_reply(reply: &[u8], code: u8) -> Result<Vcp, String> {
    if reply.len() < GET_REPLY_LEN {
        return Err(format!("resposta curta ({} bytes)", reply.len()));
    }
    let reply = &reply[..GET_REPLY_LEN];
    if xor(reply) != REPLY_SEED {
        return Err("checksum da resposta inválido".into());
    }
    if reply[2] != 0x02 {
        return Err(format!("resposta inesperada (opcode {:#04x})", reply[2]));
    }
    if reply[3] != 0 {
        return Err(format!("controle {code:#04x} não suportado pelo monitor"));
    }
    if reply[4] != code {
        return Err(format!("código VCP {:#04x} na resposta, esperado {code:#04x}", reply[4]));
    }
    Ok(Vcp {
        max: u16::from_be_bytes([reply[6], reply[7]]),
        current: u16::from_be_bytes([reply[8], reply[9]]),
    })
}

/// Porcentagem do valor atual sobre o máximo, arredondada. `None` se o máximo é zero.
pub fn percent_of(vcp: Vcp) -> Option<u32> {
    if vcp.max == 0 {
        return None;
    }
    Some((vcp.current as u32 * 100 * 2 + vcp.max as u32) / (vcp.max as u32 * 2))
}

/// Valor bruto do monitor para a porcentagem `percent` (0 a 100) numa escala de `max`.
pub fn raw_for_percent(percent: u32, max: u16) -> u16 {
    let percent = percent.min(100);
    let raw = (percent * max as u32 * 2 + 100) / 200;
    raw.min(max as u32) as u16
}

/// Porcentagem depois de um passo, sem passar de 0 e 100.
pub fn step_percent(current: u32, delta: i32) -> u32 {
    (current as i64 + delta as i64).clamp(0, 100) as u32
}

/// Abre o barramento `/dev/i2c-N` com o escravo `addr` selecionado.
pub struct Bus {
    file: File,
}

impl Bus {
    pub fn open(number: u32, addr: u16) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).custom_flags(libc::O_CLOEXEC).open(format!("/dev/i2c-{number}"))?;
        // Única chamada que não passa pela std: o ioctl que escolhe o endereço do escravo.
        // O descritor é válido (acabou de ser aberto) e o argumento é um endereço de 7 bits.
        let rc = unsafe { libc::ioctl(file.as_raw_fd(), I2C_SLAVE as _, addr as libc::c_ulong) };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { file })
    }

    /// Lê a EDID (128 bytes, a partir do offset 0). Só faz sentido com [`EDID_ADDR`].
    pub fn read_edid(&mut self) -> io::Result<Vec<u8>> {
        self.file.write_all(&[0])?;
        let mut edid = vec![0u8; 128];
        self.file.read_exact(&mut edid)?;
        Ok(edid)
    }

    /// Lê um controle VCP. Refaz o pedido se a resposta vier com checksum ou formato errado.
    pub fn get_vcp(&mut self, code: u8) -> Result<Vcp, String> {
        let request = get_vcp_request(code);
        let mut last = String::new();
        for attempt in 0..GET_TRIES {
            if attempt > 0 {
                sleep(GAP);
            }
            self.file.write_all(&request).map_err(|e| format!("escrita: {e}"))?;
            sleep(SETTLE);
            let mut reply = [0u8; GET_REPLY_LEN];
            self.file.read_exact(&mut reply).map_err(|e| format!("leitura: {e}"))?;
            match parse_get_vcp_reply(&reply, code) {
                Ok(vcp) => return Ok(vcp),
                // Erros de protocolo que não somem com outra tentativa: para já.
                Err(e) if e.contains("não suportado") => return Err(e),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Escreve um controle VCP. Quem chama espera [`GAP`] antes do próximo comando.
    pub fn set_vcp(&mut self, code: u8, value: u16) -> Result<(), String> {
        self.file.write_all(&set_vcp_request(code, value)).map_err(|e| format!("escrita: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_request_has_checksum_over_destination_and_payload() {
        // 0x6E ^ 0x51 ^ 0x82 ^ 0x01 ^ 0x10 = 0xAC
        assert_eq!(get_vcp_request(0x10), [0x51, 0x82, 0x01, 0x10, 0xAC]);
    }

    #[test]
    fn set_request_carries_the_value_big_endian() {
        let frame = set_vcp_request(0x10, 0x0032);
        assert_eq!(&frame[..6], &[0x51, 0x84, 0x03, 0x10, 0x00, 0x32]);
        assert_eq!(frame[6], DEST ^ xor(&frame[..6]));
        // O checksum fecha o pacote: XOR com o destino dá zero.
        assert_eq!(DEST ^ xor(&frame), 0);
    }

    /// Resposta de exemplo montada à mão: atual 0x0032 (50), máximo 0x0064 (100).
    fn reply(code: u8, max: u16, current: u16) -> [u8; 11] {
        let [mh, ml] = max.to_be_bytes();
        let [ch, cl] = current.to_be_bytes();
        let mut r = [0x6E, 0x88, 0x02, 0x00, code, 0x00, mh, ml, ch, cl, 0];
        r[10] = REPLY_SEED ^ xor(&r[..10]);
        r
    }

    #[test]
    fn parses_a_valid_reply() {
        let r = reply(0x10, 100, 50);
        assert_eq!(parse_get_vcp_reply(&r, 0x10), Ok(Vcp { current: 50, max: 100 }));
    }

    /// Bytes reais de um monitor (Get VCP 0x10, atual 50, máximo 100), lidos só para teste.
    #[test]
    fn parses_bytes_captured_from_a_monitor() {
        let captured = [0x6E, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x32, 0xF2];
        assert_eq!(parse_get_vcp_reply(&captured, 0x10), Ok(Vcp { current: 50, max: 100 }));
    }

    #[test]
    fn rejects_bad_checksum_short_reply_and_wrong_code() {
        let mut r = reply(0x10, 100, 50);
        r[9] ^= 1;
        assert!(parse_get_vcp_reply(&r, 0x10).unwrap_err().contains("checksum"));
        assert!(parse_get_vcp_reply(&r[..5], 0x10).unwrap_err().contains("curta"));
        let other = reply(0x12, 100, 50);
        assert!(parse_get_vcp_reply(&other, 0x10).unwrap_err().contains("esperado"));
    }

    #[test]
    fn reports_unsupported_control() {
        let mut r = [0x6E, 0x88, 0x02, 0x01, 0x10, 0x00, 0, 0, 0, 0, 0];
        r[10] = REPLY_SEED ^ xor(&r[..10]);
        assert!(parse_get_vcp_reply(&r, 0x10).unwrap_err().contains("não suportado"));
    }

    #[test]
    fn percent_uses_the_monitor_maximum() {
        assert_eq!(percent_of(Vcp { current: 50, max: 100 }), Some(50));
        // Máximo 255: 128 é 50,2% (arredonda para 50); 191 é 75%.
        assert_eq!(percent_of(Vcp { current: 128, max: 255 }), Some(50));
        assert_eq!(percent_of(Vcp { current: 191, max: 255 }), Some(75));
        assert_eq!(percent_of(Vcp { current: 0, max: 0 }), None);
    }

    #[test]
    fn raw_value_is_the_inverse_of_the_percent() {
        assert_eq!(raw_for_percent(50, 100), 50);
        assert_eq!(raw_for_percent(50, 255), 128);
        assert_eq!(raw_for_percent(100, 255), 255);
        assert_eq!(raw_for_percent(0, 255), 0);
        // Acima de 100 não passa do máximo.
        assert_eq!(raw_for_percent(150, 100), 100);
        for p in 0..=100 {
            let raw = raw_for_percent(p, 255);
            assert_eq!(percent_of(Vcp { current: raw, max: 255 }), Some(p), "p = {p}");
        }
    }

    #[test]
    fn step_clamps_between_zero_and_hundred() {
        assert_eq!(step_percent(50, 5), 55);
        assert_eq!(step_percent(50, -5), 45);
        assert_eq!(step_percent(98, 5), 100);
        assert_eq!(step_percent(3, -5), 0);
    }
}
