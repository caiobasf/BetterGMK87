//! Leitura da memória de imagens (8 MB) pelos comandos `04 1A`/`04 1B` do firmware do projeto v5.
//! Só leitura: nenhum pedido daqui apaga ou grava.

use std::time::{Duration, Instant};

use crate::copia::PortaVia;

/// Desenhos do sistema: fundo, relógio, bateria, conexão e travas.
pub const SISTEMA: std::ops::Range<usize> = 0..0x4_0000;
/// Animação de abertura.
pub const ABERTURA: std::ops::Range<usize> = 0x4_0000..0x26_0000;

const TRECHO: usize = 64_800;
const PEDACO: usize = 27;
const UNIDADE: usize = 0x1000;
/// Quanto de cada trecho é aproveitado: múltiplo de 4 KB.
const PASSO: usize = 15 * UNIDADE;
const TENTATIVAS: usize = 5;

/// Manda um pedido até vir a resposta dele. Todos os pedidos usados aqui podem ser repetidos.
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
        // Sem resposta: descarta o que chegar atrasado antes de repetir.
        while porta.recebe(Duration::from_millis(30))?.is_some() {}
    }
    Err(format!("sem resposta ao pedido {pedido:02x?}"))
}

/// Repete enquanto o teclado disser que a memória está ocupada.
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

/// Traz um trecho para a RAM do teclado e espera terminar.
fn busca(porta: &mut impl PortaVia, inicio: usize) -> Result<u32, String> {
    let [lo, hi] = ((inicio / UNIDADE) as u16).to_le_bytes();
    pede_livre(porta, [4, 0x1A, lo, hi])?;
    pede_livre(porta, [4, 0x14, 0, 0])?;
    crc_da_ram(porta)
}

/// Um trecho de 64 800 bytes, lido duas vezes da memória e conferido por CRC nas duas.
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
        // Se a tela desenhou algo no meio, ou uma leitura saiu errada, os valores não batem.
        if crate::crc32(&v) == antes && busca(porta, inicio)? == antes {
            return Ok(v);
        }
    }
    Err(format!("o trecho {inicio:#x} não confere"))
}

/// Pergunta se é o firmware do projeto com leitura da memória de imagens; devolve a versão.
pub fn identifica(porta: &mut impl PortaVia) -> Result<u8, String> {
    // A resposta usa os bytes 2 e 3, então não passa pela conferência de `pede`.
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

/// Lê `faixa` (começo múltiplo de 4 KB). A animação fica parada durante a leitura.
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
    // Termina sempre; se falhar, a tela volta sozinha em 10 s.
    let _ = pede_livre(porta, [4, 0x17, 0, 0]);
    r
}
