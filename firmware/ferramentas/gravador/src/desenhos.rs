//! Reads the image memory (8 MB) through the `04 1A`/`04 1B` commands of project firmware v5.
//! Read-only: no request made here erases or writes.

use std::time::{Duration, Instant};

use crate::copia::PortaVia;

/// System images: background, clock, battery, connection and lock icons.
pub const SISTEMA: std::ops::Range<usize> = 0..0x4_0000;
/// Boot animation.
pub const ABERTURA: std::ops::Range<usize> = 0x4_0000..0x26_0000;

const TRECHO: usize = 64_800;
const PEDACO: usize = 27;
const UNIDADE: usize = 0x1000;
/// How much of each region is actually used: a multiple of 4 KB.
const PASSO: usize = 15 * UNIDADE;
const TENTATIVAS: usize = 5;

/// Sends a request until its response arrives. Every request used here is safe to repeat.
fn pede(porta: &mut impl PortaVia, pedido: [u8; 4]) -> Result<Vec<u8>, String> {
    let mut p = [0; 32];
    p[..4].copy_from_slice(&pedido);
    for _ in 0..TENTATIVAS {
        porta.envia(&p)?;
        let fim = Instant::now() + Duration::from_millis(400);
        while let Some(r) = porta.recebe(fim.saturating_duration_since(Instant::now()))? {
            if r.len() >= 32 && r[..4] == pedido {
                return Ok(r);
            }
        }
        // No response: discard anything that arrives late before retrying.
        while porta.recebe(Duration::from_millis(30))?.is_some() {}
    }
    Err(format!("sem resposta ao pedido {pedido:02x?}"))
}

/// Retries while the keyboard reports that the memory is busy.
fn pede_livre(porta: &mut impl PortaVia, pedido: [u8; 4]) -> Result<Vec<u8>, String> {
    for _ in 0..500 {
        let r = pede(porta, pedido)?;
        match r[4] {
            0 => return Ok(r),
            2 => std::thread::sleep(Duration::from_millis(2)),
            _ => return Err(format!("o teclado recusou {pedido:02x?}")),
        }
    }
    Err("a memória de imagens ficou ocupada".into())
}

fn crc_da_ram(porta: &mut impl PortaVia) -> Result<u32, String> {
    let r = pede_livre(porta, [4, 0x12, 0, 0])?;
    Ok(u32::from_le_bytes([r[5], r[6], r[7], r[8]]))
}

/// Loads a region into the keyboard's RAM and waits for it to finish.
fn busca(porta: &mut impl PortaVia, inicio: usize) -> Result<u32, String> {
    let [lo, hi] = ((inicio / UNIDADE) as u16).to_le_bytes();
    pede_livre(porta, [4, 0x1A, lo, hi])?;
    pede_livre(porta, [4, 0x14, 0, 0])?;
    crc_da_ram(porta)
}

/// A 64,800-byte region, read twice from memory and checked by CRC both times.
fn trecho(
    porta: &mut impl PortaVia,
    inicio: usize,
    progresso: &mut impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    for _ in 0..TENTATIVAS {
        let antes = busca(porta, inicio)?;
        let mut v = Vec::with_capacity(TRECHO);
        for i in 0..TRECHO / PEDACO {
            let [lo, hi] = (i as u16).to_le_bytes();
            v.extend_from_slice(&pede_livre(porta, [4, 0x1B, lo, hi])?[5..5 + PEDACO]);
            progresso(inicio + v.len());
        }
        // If the screen redrew something midway, or a read went wrong, the values won't match.
        if crate::crc32(&v) == antes && busca(porta, inicio)? == antes {
            return Ok(v);
        }
    }
    Err(format!("o trecho {inicio:#x} não confere"))
}

/// Asks whether this is the project firmware with image-memory reads; returns the version.
pub fn identifica(porta: &mut impl PortaVia) -> Result<u8, String> {
    // The response uses bytes 2 and 3, so it doesn't go through `pede`'s validation.
    let mut p = [0; 32];
    p[0] = 4;
    porta.envia(&p)?;
    let r = porta
        .recebe(Duration::from_secs(1))?
        .ok_or("o teclado não respondeu")?;
    if r.len() < 32 || r[..4] != *b"\x04\x00KS" {
        return Err("o teclado não está com o firmware do projeto".into());
    }
    if r[5] & 16 == 0 {
        return Err(format!(
            "o firmware do projeto v{} não lê a memória de imagens: precisa da v5",
            r[4]
        ));
    }
    Ok(r[4])
}

/// Reads `faixa` (start is a multiple of 4 KB). The animation is paused during the read.
pub fn le_imagens(
    porta: &mut impl PortaVia,
    faixa: std::ops::Range<usize>,
    mut progresso: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    assert!(faixa.start.is_multiple_of(UNIDADE) && faixa.end <= ABERTURA.end);
    pede_livre(porta, [4, 0x10, 0, 0])?;
    let mut le = || {
        let mut v = Vec::with_capacity(faixa.len());
        while v.len() < faixa.len() {
            let t = trecho(porta, faixa.start + v.len(), &mut |fim| {
                progresso((fim - faixa.start).min(faixa.len()))
            })?;
            v.extend_from_slice(&t[..PASSO.min(faixa.len() - v.len())]);
        }
        Ok(v)
    };
    let r = le();
    // Always finish it; if that fails, the screen resumes on its own after 10 s.
    let _ = pede_livre(porta, [4, 0x17, 0, 0]);
    r
}
