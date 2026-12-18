//! Firmware upload over the `FFEF` interface, in the format and at the pace of the official
//! updater: one packet at a time, the next only after the echo, no retries. The simulator uses
//! this same code.

pub mod copia;
pub mod desenhos;

use std::time::Duration;

pub const RELATORIO: u8 = 0x05;
/// The project's keyboard firmware.
pub const CRC_V0105: u32 = 0x7A1B_C5FC;
/// Stock V0111: erases the V0105 at power-up.
pub const CRC_V0111: u32 = 0xB890_4DD7;

/// Channel to the keyboard: 64-byte packets, with the report ID.
pub trait Porta {
    fn envia(&mut self, p: &[u8; 64]) -> Result<(), String>;
    /// `None` = nothing arrived in time.
    fn recebe(&mut self, espera: Duration) -> Result<Option<Vec<u8>>, String>;
}

pub fn crc32(d: &[u8]) -> u32 {
    d.iter().fold(u32::MAX, |c, &x| {
        (0..8).fold(c ^ u32::from(x), |c, _| {
            c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

fn crc16(d: &[u8]) -> u16 {
    d.iter().fold(u16::MAX, |c, &x| {
        (0..8).fold(c ^ u16::from(x), |c, _| {
            c >> 1 ^ (0xA001 & (c & 1).wrapping_neg())
        })
    })
}

/// Validates the image's internal structure and returns its CRC32.
pub fn confere_imagem(img: &[u8]) -> Result<u32, String> {
    if !(0x1_0000..=0x3_0000).contains(&img.len()) || img.len() % 16 != 4 {
        return Err(format!("tamanho inesperado: {:#x}", img.len()));
    }
    let u = |i: usize| u32::from_le_bytes([img[i], img[i + 1], img[i + 2], img[i + 3]]);
    if &img[0x20..0x24] != b"KNLT" || u(0x18) as usize != img.len() {
        return Err("não é uma imagem de firmware deste teclado".into());
    }
    let crc = crc32(&img[..img.len() - 4]);
    if crc != u(img.len() - 4) {
        return Err("CRC32 da imagem não confere: arquivo corrompido".into());
    }
    Ok(crc)
}

/// Packets the official updater sends for this image.
pub fn pacotes(img: &[u8]) -> Vec<[u8; 64]> {
    let monta = |dados: &[u8]| {
        let mut p = [0xFF; 64];
        p[..4].copy_from_slice(&[RELATORIO, 2, dados.len() as u8, 0]);
        p[4..4 + dados.len()].copy_from_slice(dados);
        p
    };
    let blocos: Vec<Vec<u8>> = img
        .chunks(16)
        .enumerate()
        .map(|(i, b)| {
            let mut v = (i as u16).to_le_bytes().to_vec();
            v.extend_from_slice(b);
            v.resize(18, 0xFF);
            v.extend(crc16(&v).to_le_bytes());
            v
        })
        .collect();
    let ultimo = (blocos.len() - 1) as u16;
    let [a, b] = ultimo.to_le_bytes();
    let [c, d] = 0u16.wrapping_sub(ultimo).to_le_bytes();
    let mut v = vec![monta(&[0x01, 0xFF])];
    v.extend(blocos.chunks(3).map(|g| monta(&g.concat())));
    v.push(monta(&[0x02, 0xFF, a, b, c, d]));
    v
}

/// Asks for the CRC32 of the firmware in use (read-only).
pub fn crc_do_teclado(porta: &mut impl Porta) -> Result<u32, String> {
    let mut p = [0xFF; 64];
    p[..4].copy_from_slice(&[RELATORIO, 1, 0, 0]);
    porta.envia(&p)?;
    let r = porta
        .recebe(Duration::from_secs(3))?
        .ok_or("o teclado não respondeu à consulta de versão")?;
    if r.len() < 12 || r[..4] != [RELATORIO, 1, 8, 0] {
        return Err(format!("resposta inesperada à consulta: {r:02x?}"));
    }
    Ok(u32::from_le_bytes([r[8], r[9], r[10], r[11]]))
}

fn motivo(codigo: u8) -> &'static str {
    match codigo {
        1 => "pacote fora de ordem",
        3 => "CRC de um pacote",
        4 => "gravação do cabeçalho",
        7 => "CRC da imagem inteira",
        9 => "tamanho de pacote",
        10 => "cabeçalho da imagem",
        11 => "tamanho da imagem",
        13 => "tempo esgotado",
        _ => "motivo desconhecido",
    }
}

/// Sends the image. `Ok` only if the keyboard reports success; on any failure, stops immediately.
pub fn envia_imagem(
    porta: &mut impl Porta,
    img: &[u8],
    mut progresso: impl FnMut(usize, usize),
) -> Result<(), String> {
    confere_imagem(img)?;
    let todos = pacotes(img);
    let fim = todos.len() - 1;
    for (i, p) in todos.iter().enumerate() {
        porta.envia(p).map_err(|e| format!("pacote {i}: {e}"))?;
        // The first prepares the write and the last verifies everything.
        let espera = Duration::from_secs(if i == 0 || i == fim { 15 } else { 3 });
        let r = porta
            .recebe(espera)
            .map_err(|e| format!("pacote {i}: {e}"))?
            .ok_or(format!("pacote {i} de {fim}: o teclado parou de responder"))?;
        if r.len() >= 7 && r[..6] == [RELATORIO, 2, 3, 0, 6, 0xFF] {
            return match r[6] {
                0 if i == fim => Ok(()),
                c => Err(format!(
                    "o teclado recusou no pacote {i}: {} ({c})",
                    motivo(c)
                )),
            };
        }
        // Only the start: the firmware changes one byte (the marker) in the echo of one of the packets.
        if r.len() < 6 || r[..6] != p[..6] || i == fim {
            return Err(format!("pacote {i}: resposta inesperada {r:02x?}"));
        }
        progresso(i + 1, todos.len());
    }
    unreachable!("o último pacote sempre termina")
}
