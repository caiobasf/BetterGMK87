//! Reads the chip's flash through the VIA `0x03` command of the test image. Read-only.

use std::time::Duration;

/// VIA channel: 32-byte packets, no report ID.
pub trait PortaVia {
    fn envia(&mut self, p: &[u8; 32]) -> Result<(), String>;
    fn recebe(&mut self, espera: Duration) -> Result<Option<Vec<u8>>, String>;
}

fn pede(porta: &mut impl PortaVia, pedido: &[u8], confere: usize) -> Result<Vec<u8>, String> {
    let mut p = [0; 32];
    p[..pedido.len()].copy_from_slice(pedido);
    porta.envia(&p)?;
    let r = porta
        .recebe(Duration::from_secs(1))?
        .ok_or(format!("sem resposta ao pedido {pedido:02x?}"))?;
    if r.len() < 32 || r[..confere] != pedido[..confere] {
        return Err(format!("resposta inesperada a {pedido:02x?}: {r:02x?}"));
    }
    Ok(r)
}

/// Asks whether this is the project firmware (VIA `04 00`) and returns its version.
pub fn identifica(porta: &mut impl PortaVia) -> Result<u8, String> {
    let r = pede(porta, &[4, 0], 2)?;
    if &r[2..4] != b"KS" || r[5] & 2 == 0 {
        return Err("o teclado não está com a imagem de teste".into());
    }
    Ok(r[4])
}

pub fn le_flash(
    porta: &mut impl PortaVia,
    inicio: usize,
    tamanho: usize,
    mut progresso: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    let mut v = Vec::with_capacity(tamanho);
    while v.len() < tamanho {
        let n = 27.min(tamanho - v.len());
        let e = ((inicio + v.len()) as u32).to_be_bytes();
        let r = pede(porta, &[3, e[1], e[2], e[3], n as u8], 5)?;
        v.extend_from_slice(&r[5..5 + n]);
        progresso(v.len());
    }
    Ok(v)
}

/// Reads the firmware stored in `banco`, including the active marker, and checks size and CRC32.
pub fn le_firmware(
    porta: &mut impl PortaVia,
    banco: usize,
    progresso: impl FnMut(usize),
) -> Result<(Vec<u8>, u32), String> {
    let c = le_flash(porta, banco + 0x18, 12, |_| {})?;
    let tam = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
    if &c[9..12] != b"NLT" || !(0x1_0000..=0x3_F000).contains(&tam) {
        return Err(format!("não há firmware em {banco:#x}"));
    }
    let mut img = le_flash(porta, banco, tam, progresso)?;
    img[0x20] = 0x4B;
    let crc = crate::confere_imagem(&img)?;
    Ok((img, crc))
}
