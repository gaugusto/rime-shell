//! Descoberta de qual barramento DDC/CI pertence a qual saída (DP-1, DP-2…).
//!
//! O sysfs não liga o conector ao barramento nas placas NVIDIA com driver proprietário. Então:
//! 1. candidatos: adaptadores i2c cujo nome é de placa de vídeo (`NVIDIA`, `AMDGPU`, `i915`),
//!    nunca os SMBus da placa-mãe;
//! 2. lê a EDID (0x50) de cada candidato;
//! 3. compara com a EDID de cada conector conectado em `/sys/class/drm/cardN-SAIDA/edid`.
//!
//! Uma correspondência só vale se for única: EDIDs iguais (dois monitores do mesmo modelo que
//! o barramento não diferencia) ou um barramento reclamado por duas saídas ficam de fora, com
//! aviso.

use std::fs;
use std::process::ExitCode;
use std::time::Instant;

use crate::ddc::{self, Bus, EDID_ADDR, VCP_LUMINANCE};

/// Nomes de adaptadores i2c que podem levar DDC/CI de placa de vídeo.
const GPU_BUS_NAMES: &[&str] = &["NVIDIA", "AMDGPU", "i915"];

/// Uma saída ligada ao seu barramento DDC/CI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Nome da saída no niri (ex.: `DP-1`).
    pub output: String,
    /// Número do barramento (`/dev/i2c-N`).
    pub bus: u32,
}

/// Conector conectado: nome (`DP-1`) e EDID de 128 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connector {
    pub output: String,
    pub edid: Vec<u8>,
}

/// Resultado do casamento: os pares únicos e os avisos (ambiguidades descartadas).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Matching {
    pub found: Vec<Found>,
    pub warnings: Vec<String>,
}

/// Compara a EDID de cada barramento com a de cada conector. `buses` traz (número, EDID lida
/// ou `None` se o barramento não respondeu).
pub fn match_outputs(buses: &[(u32, Option<Vec<u8>>)], connectors: &[Connector]) -> Matching {
    let mut out = Matching::default();
    let mut candidates = Vec::new();
    for connector in connectors {
        let same: Vec<u32> = buses
            .iter()
            .filter(|(_, edid)| edid.as_deref().is_some_and(|e| edid_matches(e, &connector.edid)))
            .map(|(bus, _)| *bus)
            .collect();
        match same.as_slice() {
            [] => {}
            [bus] => candidates.push(Found { output: connector.output.clone(), bus: *bus }),
            _ => out.warnings.push(format!(
                "{}: a EDID é igual à de mais de um barramento; não dá para saber qual é (ignorado)",
                connector.output
            )),
        }
    }
    // Um barramento só serve a uma saída: se duas reclamam o mesmo, nenhuma vale.
    for f in &candidates {
        if candidates.iter().filter(|g| g.bus == f.bus).count() > 1 {
            out.warnings.push(format!("{}: o barramento i2c-{} é reclamado por mais de uma saída (ignorado)", f.output, f.bus));
        } else {
            out.found.push(f.clone());
        }
    }
    out
}

/// As duas EDIDs têm o mesmo bloco base de 128 bytes (o do monitor; extensões podem diferir).
fn edid_matches(bus_edid: &[u8], connector_edid: &[u8]) -> bool {
    bus_edid.len() >= 128 && connector_edid.len() >= 128 && bus_edid[..128] == connector_edid[..128]
}

/// Números dos adaptadores i2c de placa de vídeo, pela pasta `/sys/class/i2c-dev`.
pub fn gpu_buses() -> Vec<u32> {
    let Ok(entries) = fs::read_dir("/sys/class/i2c-dev") else { return Vec::new() };
    let mut buses: Vec<u32> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = fs::read_to_string(e.path().join("name")).ok()?;
            let number = e.file_name().to_str()?.strip_prefix("i2c-")?.parse::<u32>().ok()?;
            let is_gpu = GPU_BUS_NAMES.iter().any(|g| name.contains(g)) && !name.contains("SMBus");
            is_gpu.then_some(number)
        })
        .collect();
    buses.sort_unstable();
    buses
}

/// Conectores conectados com EDID, pela pasta `/sys/class/drm` (`cardN-SAIDA`).
pub fn connected_connectors() -> Vec<Connector> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else { return Vec::new() };
    let mut out: Vec<Connector> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let dir = e.path();
            let status = fs::read_to_string(dir.join("status")).ok()?;
            if status.trim() != "connected" {
                return None;
            }
            // `card1-DP-1` -> `DP-1`; `card1` (sem saída) não tem o traço depois do cardN.
            let name = e.file_name().to_str()?.to_string();
            let output = name.split_once('-')?.1.to_string();
            let edid = fs::read(dir.join("edid")).ok().filter(|e| e.len() >= 128)?;
            Some(Connector { output, edid })
        })
        .collect();
    out.sort_by(|a, b| a.output.cmp(&b.output));
    out.dedup_by(|a, b| a.output == b.output);
    out
}

/// Lê a EDID de cada barramento de placa de vídeo (leitura pura).
fn read_buses() -> Vec<(u32, Option<Vec<u8>>)> {
    gpu_buses()
        .into_iter()
        .map(|number| {
            let edid = Bus::open(number, EDID_ADDR).and_then(|mut b| b.read_edid()).ok();
            (number, edid)
        })
        .collect()
}

/// Descobre o barramento de cada saída conectada. Só lê a EDID.
pub fn discover() -> Matching {
    match_outputs(&read_buses(), &connected_connectors())
}

/// `rime-osd --probe`: mostra barramento, saída, brilho atual e máximo. Só lê.
pub fn probe() -> ExitCode {
    let buses = read_buses();
    for (number, edid) in &buses {
        match edid {
            Some(edid) => println!("i2c-{number}: EDID lida, monitor {}", edid_name(edid).unwrap_or_else(|| "?".into())),
            None => println!("i2c-{number}: sem EDID"),
        }
    }
    let connectors = connected_connectors();
    println!("conectores conectados: {}", names(&connectors));
    let matching = match_outputs(&buses, &connectors);
    for w in &matching.warnings {
        println!("aviso: {w}");
    }
    if matching.found.is_empty() {
        println!("nenhuma saída casou com um barramento DDC/CI");
        return ExitCode::FAILURE;
    }
    for found in &matching.found {
        let started = Instant::now();
        let line = match Bus::open(found.bus, ddc::DDC_ADDR) {
            Ok(mut bus) => match bus.get_vcp(VCP_LUMINANCE) {
                Ok(vcp) => format!(
                    "brilho {}/{} ({}%)",
                    vcp.current,
                    vcp.max,
                    ddc::percent_of(vcp).map_or("?".into(), |p| p.to_string())
                ),
                Err(e) => format!("não respondeu ao Get VCP: {e}"),
            },
            Err(e) => format!("não abriu o barramento: {e}"),
        };
        println!("{} -> i2c-{}: {line} (em {} ms)", found.output, found.bus, started.elapsed().as_millis());
        std::thread::sleep(ddc::GAP);
    }
    ExitCode::SUCCESS
}

fn names(connectors: &[Connector]) -> String {
    connectors.iter().map(|c| c.output.as_str()).collect::<Vec<_>>().join(", ")
}

/// Nome do monitor no descritor "nome do produto" (tag 0xFC) da EDID, se houver.
fn edid_name(edid: &[u8]) -> Option<String> {
    (54..126).step_by(18).find_map(|i| {
        let d = edid.get(i..i + 18)?;
        // O texto termina num '\n' ou em zeros de preenchimento.
        (d[..3] == [0, 0, 0] && d[3] == 0xFC).then(|| {
            let text = String::from_utf8_lossy(&d[5..]);
            text.split(['\n', '\0']).next().unwrap_or_default().trim().to_string()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edid(seed: u8) -> Vec<u8> {
        let mut e = vec![seed; 128];
        e[0] = 0x00;
        e
    }

    fn connector(output: &str, edid: Vec<u8>) -> Connector {
        Connector { output: output.into(), edid }
    }

    fn pairs(m: &Matching) -> Vec<(String, u32)> {
        m.found.iter().map(|f| (f.output.clone(), f.bus)).collect()
    }

    #[test]
    fn pairs_each_output_with_the_bus_that_has_its_edid() {
        let buses = vec![(2, Some(edid(1))), (3, Some(edid(2)))];
        let connectors = vec![connector("DP-1", edid(2)), connector("DP-2", edid(1))];
        let m = match_outputs(&buses, &connectors);
        assert_eq!(pairs(&m), vec![("DP-1".to_string(), 3), ("DP-2".to_string(), 2)]);
        assert!(m.warnings.is_empty());
    }

    #[test]
    fn bus_without_edid_or_without_match_is_ignored_silently() {
        let buses = vec![(0, None), (1, Some(edid(9)))];
        let m = match_outputs(&buses, &[connector("DP-1", edid(1))]);
        assert!(m.found.is_empty());
        assert!(m.warnings.is_empty());
    }

    #[test]
    fn identical_edids_are_ambiguous_and_warned() {
        let buses = vec![(2, Some(edid(5))), (3, Some(edid(5)))];
        let m = match_outputs(&buses, &[connector("DP-1", edid(5))]);
        assert!(m.found.is_empty());
        assert_eq!(m.warnings.len(), 1);
    }

    #[test]
    fn a_bus_claimed_by_two_outputs_is_dropped() {
        let buses = vec![(2, Some(edid(7)))];
        let connectors = vec![connector("DP-1", edid(7)), connector("DP-2", edid(7))];
        let m = match_outputs(&buses, &connectors);
        assert!(m.found.is_empty());
    }

    #[test]
    fn reads_the_product_name_descriptor() {
        let mut e = vec![0u8; 128];
        e[54..57].copy_from_slice(&[0, 0, 0]);
        e[57] = 0xFC;
        e[59..64].copy_from_slice(b"34R83");
        e[64] = b'Q';
        e[65] = b'\n';
        assert_eq!(edid_name(&e).as_deref(), Some("34R83Q"));
        assert_eq!(edid_name(&[0u8; 128]), None);
    }
}
