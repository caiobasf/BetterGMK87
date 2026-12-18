//! Gravação de firmware pela interface `FFEF`, no formato e no ritmo do atualizador oficial: um
//! pacote por vez, o próximo só depois do eco, nenhuma repetição. É o mesmo código do `gravador`
//! (`firmware/ferramentas/gravador`), conferido no simulador com o atualizador real do firmware.
//!
//! **Pode inutilizar o teclado.** Quem chama confere antes: imagem íntegra, cópia de segurança
//! feita e o OK do dono. A gravação vai para o banco que não está em uso; quem decide se ela fica é
//! o firmware do projeto (confirmar/voltar, [`confirm`] e [`roll_back`]).

use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::chip::check_image;
use crate::device::{PRODUCT_ID, VENDOR_ID};
use crate::error::{Error, Result};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, VIA_PACKET};

/// Usage page da interface de atualização (só no cabo).
pub const UPDATE_USAGE_PAGE: u16 = 0xFFEF;
const REPORT: u8 = 0x05;
/// V0111 de fábrica: ao ligar, apaga o outro banco (não há volta depois dele).
pub const CRC_V0111: u32 = 0xB890_4DD7;
/// V0105 de fábrica: o único de fábrica de que se sabe gravar outro firmware (como o `gravador`).
pub const CRC_V0105: u32 = 0x7A1B_C5FC;
/// Revisão USB que o V0105 mostra.
pub const REVISION_V0105: u16 = 0x0105;

/// Canal com a interface de atualização: pacotes de 64 bytes, com o report ID.
pub trait UpdatePort {
    fn write(&mut self, packet: &[u8; 64]) -> Result<()>;
    /// `None` = nada chegou a tempo.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;
}

/// A interface `FFEF` do teclado no cabo.
pub struct HidUpdate(HidDevice);

impl UpdatePort for HidUpdate {
    fn write(&mut self, p: &[u8; 64]) -> Result<()> {
        match self.0.write(p)? {
            64 => Ok(()),
            n => Err(Error::Hid(format!("só {n} bytes enviados"))),
        }
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        let mut r = [0; 64];
        let ms = i32::try_from(timeout.as_millis())
            .unwrap_or(i32::MAX)
            .max(1);
        let n = self.0.read_timeout(&mut r, ms)?;
        Ok((n > 0).then(|| r[..n].to_vec()))
    }
}

/// Abre a interface de atualização. Exige exatamente um teclado no cabo.
pub fn open_updater() -> Result<(HidUpdate, u16)> {
    let api = HidApi::new()?;
    let found: Vec<_> = api
        .device_list()
        .filter(|d| {
            (d.vendor_id(), d.product_id(), d.usage_page())
                == (VENDOR_ID, PRODUCT_ID, UPDATE_USAGE_PAGE)
        })
        .collect();
    let [info] = found[..] else {
        return Err(Error::InvalidValue(format!(
            "esperava um teclado no cabo, achei {}",
            found.len()
        )));
    };
    let revision = info.release_number();
    Ok((HidUpdate(info.open_device(&api)?), revision))
}

fn crc16(d: &[u8]) -> u16 {
    d.iter().fold(u16::MAX, |c, &x| {
        (0..8).fold(c ^ u16::from(x), |c, _| {
            c >> 1 ^ (0xA001 & (c & 1).wrapping_neg())
        })
    })
}

/// Pacotes que o atualizador oficial manda para esta imagem.
pub fn packets(img: &[u8]) -> Vec<[u8; 64]> {
    let wrap = |data: &[u8]| {
        let mut p = [0xFF; 64];
        p[..4].copy_from_slice(&[REPORT, 2, data.len() as u8, 0]);
        p[4..4 + data.len()].copy_from_slice(data);
        p
    };
    let blocks: Vec<Vec<u8>> = img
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
    let last = (blocks.len() - 1) as u16;
    let [a, b] = last.to_le_bytes();
    let [c, d] = 0u16.wrapping_sub(last).to_le_bytes();
    let mut v = vec![wrap(&[0x01, 0xFF])];
    v.extend(blocks.chunks(3).map(|g| wrap(&g.concat())));
    v.push(wrap(&[0x02, 0xFF, a, b, c, d]));
    v
}

/// CRC32 do firmware em uso (só leitura).
pub fn running_crc(port: &mut impl UpdatePort) -> Result<u32> {
    let mut p = [0xFF; 64];
    p[..4].copy_from_slice(&[REPORT, 1, 0, 0]);
    port.write(&p)?;
    let r = port.read(Duration::from_secs(3))?.ok_or_else(|| {
        Error::InvalidValue("o teclado não respondeu à consulta de versão".into())
    })?;
    if r.len() < 12 || r[..4] != [REPORT, 1, 8, 0] {
        return Err(Error::UnexpectedPacket(format!(
            "resposta à consulta de versão: {r:02x?}"
        )));
    }
    Ok(u32::from_le_bytes([r[8], r[9], r[10], r[11]]))
}

fn reason(code: u8) -> &'static str {
    match code {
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

/// Envia a imagem. `Ok` só se o teclado disser que deu certo; em qualquer falha, para na hora e
/// não repete nada. `progress` recebe (enviados, total).
pub fn send_image(
    port: &mut impl UpdatePort,
    img: &[u8],
    mut progress: impl FnMut(usize, usize),
) -> Result<()> {
    check_image(img)?;
    let all = packets(img);
    let end = all.len() - 1;
    for (i, p) in all.iter().enumerate() {
        port.write(p)?;
        // O primeiro prepara a gravação e o último confere tudo.
        let wait = Duration::from_secs(if i == 0 || i == end { 15 } else { 3 });
        let r = port.read(wait)?.ok_or_else(|| {
            Error::InvalidValue(format!("pacote {i} de {end}: o teclado parou de responder"))
        })?;
        if r.len() >= 7 && r[..6] == [REPORT, 2, 3, 0, 6, 0xFF] {
            return match r[6] {
                0 if i == end => Ok(()),
                c => Err(Error::InvalidValue(format!(
                    "o teclado recusou no pacote {i}: {} ({c})",
                    reason(c)
                ))),
            };
        }
        // Só o começo: o firmware troca um byte (a marca) no eco de um dos pacotes.
        if r.len() < 6 || r[..6] != p[..6] || i == end {
            return Err(Error::UnexpectedPacket(format!(
                "pacote {i}: resposta {r:02x?}"
            )));
        }
        progress(i + 1, all.len());
    }
    unreachable!("o último pacote sempre termina")
}

/// Firmware do projeto: a imagem em uso passa a ficar ao religar. Só pelo cabo. Não repete.
pub fn confirm(port: &mut impl ViaPort) -> Result<()> {
    fixed(port, [COMMAND, 2, b'S', b'I', b'M'])
}

/// Firmware do projeto: a imagem do outro banco volta ao religar. Só pelo cabo. Não repete.
pub fn roll_back(port: &mut impl ViaPort) -> Result<()> {
    fixed(port, [COMMAND, 3, b'V', b'O', b'L'])
}

fn fixed(port: &mut impl ViaPort, args: [u8; 5]) -> Result<()> {
    let mut p = [0u8; VIA_PACKET];
    p[..5].copy_from_slice(&args);
    let r = exchange(port, &p, 2)?;
    match r[2] {
        0 => Ok(()),
        _ => Err(Error::InvalidValue(
            "o teclado recusou; confira os bancos antes de desligar".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_match_the_tested_flasher() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../firmware/projeto");
        let Ok(img) = std::fs::read(format!("{dir}/gmk87_projeto_v7_47C153FA.bin")) else {
            return;
        };
        let ours = packets(&img);
        let theirs = gravador::pacotes(&img);
        assert_eq!(ours, theirs);
        assert_eq!(check_image(&img).unwrap(), 0x47C1_53FA);
    }

    /// Teclado que ecoa tudo e aceita no fim, para conferir o ritmo.
    struct Echo(Vec<[u8; 64]>, Option<Vec<u8>>, usize);

    impl UpdatePort for Echo {
        fn write(&mut self, p: &[u8; 64]) -> Result<()> {
            self.0.push(*p);
            self.1 = Some(if self.0.len() == self.2 {
                vec![REPORT, 2, 3, 0, 6, 0xFF, 0]
            } else {
                p.to_vec()
            });
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.1.take())
        }
    }

    #[test]
    fn whole_image_is_sent_once_and_a_bad_image_never_starts() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../firmware/projeto");
        let Ok(img) = std::fs::read(format!("{dir}/gmk87_projeto_v7_47C153FA.bin")) else {
            return;
        };
        let n = packets(&img).len();
        let mut port = Echo(Vec::new(), None, n);
        send_image(&mut port, &img, |_, _| {}).unwrap();
        assert_eq!(port.0.len(), n);
        let mut bad = img.clone();
        bad[0x1000] ^= 1;
        let mut port = Echo(Vec::new(), None, n);
        assert!(send_image(&mut port, &bad, |_, _| {}).is_err());
        assert!(port.0.is_empty());
    }
}
