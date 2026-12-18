//! Firmware flashing through the `FFEF` interface, in the format and at the pace of the official
//! updater: one packet at a time, the next only after the echo, no retries. It is the same code
//! as the `gravador` (`firmware/ferramentas/gravador`), checked in the simulator against the
//! firmware's real updater.
//!
//! **It can brick the keyboard.** The caller checks beforehand: intact image, backup made and
//! the owner's OK. The write goes to the bank that is not in use; the project firmware decides
//! whether it stays (confirm/roll back, [`confirm`] and [`roll_back`]).

use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::chip::check_image;
use crate::device::{PRODUCT_ID, VENDOR_ID};
use crate::error::{Error, Result};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, VIA_PACKET};

/// Usage page of the update interface (cable only).
pub const UPDATE_USAGE_PAGE: u16 = 0xFFEF;
const REPORT: u8 = 0x05;
/// Factory V0111: on power-up, it erases the other bank (there is no way back after it).
pub const CRC_V0111: u32 = 0xB890_4DD7;
/// Factory V0105: the only factory firmware known to be able to flash another firmware (as the
/// `gravador` does).
pub const CRC_V0105: u32 = 0x7A1B_C5FC;
/// USB revision that the V0105 reports.
pub const REVISION_V0105: u16 = 0x0105;

/// Channel to the update interface: 64-byte packets, including the report ID.
pub trait UpdatePort {
    fn write(&mut self, packet: &[u8; 64]) -> Result<()>;
    /// `None` = nothing arrived in time.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;
}

/// The `FFEF` interface of the keyboard on the cable.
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

/// Opens the update interface. Requires exactly one keyboard on the cable.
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

/// Packets the official updater sends for this image.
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

/// CRC32 of the firmware in use (read-only).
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

/// Sends the image. `Ok` only if the keyboard says it succeeded; on any failure, it stops
/// immediately and retries nothing. `progress` receives (sent, total).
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
        // The first prepares the write and the last verifies everything.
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
        // Only the start: the firmware swaps one byte (the marker) in the echo of one of the
        // packets.
        if r.len() < 6 || r[..6] != p[..6] || i == end {
            return Err(Error::UnexpectedPacket(format!(
                "pacote {i}: resposta {r:02x?}"
            )));
        }
        progress(i + 1, all.len());
    }
    unreachable!("o último pacote sempre termina")
}

/// Project firmware: the image in use becomes the one kept after power-cycling. Cable only. No
/// retries.
pub fn confirm(port: &mut impl ViaPort) -> Result<()> {
    fixed(port, [COMMAND, 2, b'S', b'I', b'M'])
}

/// Project firmware: the image in the other bank comes back after power-cycling. Cable only. No
/// retries.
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

    /// Keyboard that echoes everything and accepts at the end, to check the pacing.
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
