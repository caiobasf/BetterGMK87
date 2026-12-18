//! Leitura do chip para a cópia de segurança, com o firmware do projeto: a flash inteira (os dois
//! bancos de firmware, a config, as teclas e os pareamentos) pelo VIA `0x03`, e a memória de
//! imagens pelos pedidos `04 1A`/`04 1B` (`firmware/README.md`). **Nada aqui apaga ou grava.**
//!
//! O firmware de fábrica não deixa ler o chip: a cópia só é possível com o do projeto rodando.

use tracing::debug;

use crate::error::{Error, Result};
use crate::project::{exchange, COMMAND};
use crate::project_upload::checksum;
use crate::via::{ViaPort, VIA_PACKET};

/// Tamanho da flash do chip.
pub const FLASH_LEN: usize = 0x10_0000;
/// Onde começam os dois bancos de firmware.
pub const BANKS: [usize; 2] = [0, 0x4_0000];
/// A partir daqui: config, teclas, macros e pareamentos. Os firmwares do projeto nunca gravam aí.
pub const DATA_START: usize = 0x8_0000;
/// Desenhos do sistema (fundo e relógio) na memória de imagens.
pub const SYSTEM: std::ops::Range<usize> = 0..0x4_0000;

/// Bytes por leitura da flash.
const FLASH_PIECE: usize = 27;
const TRIES: usize = 5;
/// Marca de firmware ativo no byte `0x20` do banco.
const ACTIVE: u8 = 0x4B;

/// Firmware achado num banco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankImage {
    pub start: usize,
    /// A imagem como o atualizador a recebe (com a marca de ativo).
    pub image: Vec<u8>,
    /// CRC32 de dentro da imagem, conferido.
    pub crc: u32,
    /// Era o banco em uso quando foi lido.
    pub active: bool,
}

/// De onde vem um firmware achado no chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Do fabricante, numa versão conhecida.
    Factory,
    /// Uma das versões do projeto.
    Project,
    /// Não está na lista. Pode ser outra versão de fábrica: outros teclados vêm com outras
    /// (V0104, V0112…), então nunca supor que o firmware de fábrica é o V0105.
    Unknown,
}

/// Versões conhecidas, pelo CRC32 (`firmware/VERSOES.txt`).
const KNOWN: [(u32, &str, Origin); 12] = [
    (0x7A1B_C5FC, "V0105 (fábrica)", Origin::Factory),
    (0xB890_4DD7, "V0111 (fábrica)", Origin::Factory),
    (0x5DCC_7862, "projeto v1", Origin::Project),
    (0x350F_4A91, "projeto v1b", Origin::Project),
    (0xD1D7_DE5F, "projeto v2", Origin::Project),
    (0x1FFD_DDED, "projeto v3", Origin::Project),
    (0x1F14_9D6A, "projeto v4", Origin::Project),
    (0x05DA_387E, "projeto v5", Origin::Project),
    (0x5E68_635B, "projeto v6", Origin::Project),
    (0x47C1_53FA, "projeto v7", Origin::Project),
    (0x2EE7_8D02, "projeto v8", Origin::Project),
    (0x9A0F_F193, "projeto v9", Origin::Project),
];

/// Nome e origem de um firmware pelo CRC32.
pub fn identify_firmware(crc: u32) -> (String, Origin) {
    KNOWN.iter().find(|(c, ..)| *c == crc).map_or_else(
        || (format!("desconhecido {crc:08X}"), Origin::Unknown),
        |(_, name, origin)| ((*name).to_string(), *origin),
    )
}

/// Confere uma imagem de firmware do GMK87 por dentro e devolve o CRC32 dela (o mesmo que o
/// atualizador oficial e o `gravador` usam).
pub fn check_image(img: &[u8]) -> Result<u32> {
    if !(0x1_0000..=0x3_0000).contains(&img.len()) || img.len() % 16 != 4 {
        return Err(Error::InvalidValue(format!(
            "imagem de firmware com tamanho inesperado: {:#x}",
            img.len()
        )));
    }
    let word = |i: usize| u32::from_le_bytes([img[i], img[i + 1], img[i + 2], img[i + 3]]);
    if &img[0x20..0x24] != b"KNLT" || word(0x18) as usize != img.len() {
        return Err(Error::InvalidValue(
            "não é uma imagem de firmware deste teclado".into(),
        ));
    }
    let crc = checksum(&img[..img.len() - 4]);
    if crc != word(img.len() - 4) {
        return Err(Error::Checksum("CRC32 da imagem de firmware".into()));
    }
    Ok(crc)
}

/// Firmware no banco que começa em `start` de uma cópia da flash, se houver um inteiro.
pub fn bank_in(flash: &[u8], start: usize) -> Option<BankImage> {
    let header = flash.get(start..start + 0x24)?;
    let size =
        u32::from_le_bytes([header[0x18], header[0x19], header[0x1A], header[0x1B]]) as usize;
    if &header[0x21..0x24] != b"NLT" || !(0x1_0000..=0x3_F000).contains(&size) {
        return None;
    }
    let mut image = flash.get(start..start + size)?.to_vec();
    let active = image[0x20] == ACTIVE;
    image[0x20] = ACTIVE;
    let crc = check_image(&image).ok()?;
    Some(BankImage {
        start,
        image,
        crc,
        active,
    })
}

fn request(port: &mut impl ViaPort, args: &[u8], key: usize) -> Result<[u8; VIA_PACKET]> {
    let mut p = [0u8; VIA_PACKET];
    p[..args.len()].copy_from_slice(args);
    let mut last = Err(Error::NotProjectFirmware);
    for _ in 0..TRIES {
        last = exchange(port, &p, key);
        match &last {
            Err(Error::Timeout { .. }) => {
                // Descarta respostas atrasadas antes de repetir.
                while port.read(std::time::Duration::from_millis(20))?.is_some() {}
            }
            _ => return last,
        }
    }
    last
}

/// Lê `len` bytes da flash a partir de `start`. `progress` recebe quantos já vieram.
pub fn read_flash(
    port: &mut impl ViaPort,
    start: usize,
    len: usize,
    mut progress: impl FnMut(usize),
) -> Result<Vec<u8>> {
    if start + len > FLASH_LEN {
        return Err(Error::InvalidValue("leitura além da flash".into()));
    }
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        let n = FLASH_PIECE.min(len - out.len());
        let [_, a, b, c] = ((start + out.len()) as u32).to_be_bytes();
        let r = request(port, &[0x03, a, b, c, n as u8], 5)?;
        out.extend_from_slice(&r[5..5 + n]);
        progress(out.len());
    }
    Ok(out)
}

/// Pedido da memória de imagens, esperando enquanto ela estiver ocupada.
fn image_request(port: &mut impl ViaPort, args: [u8; 4]) -> Result<[u8; VIA_PACKET]> {
    for _ in 0..500 {
        let r = request(port, &[COMMAND, args[1], args[2], args[3]], 4)?;
        match r[4] {
            0 => return Ok(r),
            2 => std::thread::sleep(std::time::Duration::from_millis(2)),
            s => {
                return Err(Error::InvalidValue(format!(
                    "o teclado recusou a leitura 0x{:02x} ({s})",
                    args[1]
                )))
            }
        }
    }
    Err(Error::InvalidValue(
        "a memória de imagens do teclado ficou ocupada".into(),
    ))
}

const IMAGE_CHUNK: usize = 64_800;
const IMAGE_PIECE: usize = 27;
const IMAGE_UNIT: usize = 0x1000;
/// Quanto de cada trecho é aproveitado: múltiplo de 4 KB.
const IMAGE_STEP: usize = 15 * IMAGE_UNIT;

/// Traz um trecho para a RAM e devolve o CRC32 dela.
fn fetch(port: &mut impl ViaPort, start: usize) -> Result<u32> {
    let [lo, hi] = ((start / IMAGE_UNIT) as u16).to_le_bytes();
    image_request(port, [COMMAND, 0x1A, lo, hi])?;
    image_request(port, [COMMAND, 0x14, 0, 0])?;
    let r = image_request(port, [COMMAND, 0x12, 0, 0])?;
    Ok(u32::from_le_bytes([r[5], r[6], r[7], r[8]]))
}

/// Um trecho, conferido pelo CRC da RAM antes e depois (a tela pode desenhar no meio).
fn image_chunk(
    port: &mut impl ViaPort,
    start: usize,
    progress: &mut impl FnMut(usize),
) -> Result<Vec<u8>> {
    for attempt in 0..TRIES {
        let before = fetch(port, start)?;
        let mut v = Vec::with_capacity(IMAGE_CHUNK);
        for i in 0..IMAGE_CHUNK / IMAGE_PIECE {
            let [lo, hi] = (i as u16).to_le_bytes();
            let r = image_request(port, [COMMAND, 0x1B, lo, hi])?;
            v.extend_from_slice(&r[5..5 + IMAGE_PIECE]);
            progress(v.len());
        }
        if checksum(&v) == before && fetch(port, start)? == before {
            return Ok(v);
        }
        debug!(
            start,
            attempt, "trecho da memória de imagens não conferiu; de novo"
        );
    }
    Err(Error::Checksum(format!(
        "trecho {start:#x} da memória de imagens"
    )))
}

/// Lê `range` da memória de imagens (firmware do projeto v5 em diante). A animação fica parada
/// enquanto isso; a tela volta no fim, mesmo com erro.
pub fn read_images(
    port: &mut impl ViaPort,
    range: std::ops::Range<usize>,
    mut progress: impl FnMut(usize),
) -> Result<Vec<u8>> {
    if !range.start.is_multiple_of(IMAGE_UNIT) {
        return Err(Error::InvalidValue(
            "começo fora de um bloco de 4 KB".into(),
        ));
    }
    image_request(port, [COMMAND, 0x10, 0, 0])?;
    let mut read = || {
        let mut v = Vec::with_capacity(range.len());
        while v.len() < range.len() {
            let done = v.len();
            let chunk = image_chunk(port, range.start + done, &mut |n| {
                progress((done + n).min(range.len()))
            })?;
            v.extend_from_slice(&chunk[..IMAGE_STEP.min(range.len() - done)]);
        }
        Ok(v)
    };
    let result = read();
    let finished = image_request(port, [COMMAND, 0x17, 0, 0]);
    result.and_then(|v| finished.map(|_| v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Imagem mínima válida: cabeçalho, tamanho e CRC no fim.
    fn image(len: usize, fill: u8) -> Vec<u8> {
        let mut v = vec![fill; len];
        v[0x18..0x1C].copy_from_slice(&(len as u32).to_le_bytes());
        v[0x20..0x24].copy_from_slice(b"KNLT");
        let crc = checksum(&v[..len - 4]);
        v[len - 4..].copy_from_slice(&crc.to_le_bytes());
        v
    }

    #[test]
    fn real_project_images_pass_the_check() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../firmware/projeto");
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for f in list.flatten() {
            let img = std::fs::read(f.path()).unwrap();
            let crc = check_image(&img).unwrap();
            let name = f.file_name().to_string_lossy().into_owned();
            assert!(name.contains(&format!("{crc:08X}")), "{name}: {crc:08X}");
        }
    }

    #[test]
    fn banks_are_found_in_a_flash_copy() {
        let mut flash = vec![0xFF; FLASH_LEN];
        let a = image(0x1_0004, 0x11);
        let b = image(0x2_0004, 0x22);
        flash[..a.len()].copy_from_slice(&a);
        flash[0x4_0000..0x4_0000 + b.len()].copy_from_slice(&b);
        flash[0x20] = 0; // o banco 0 está desativado
        let first = bank_in(&flash, 0).unwrap();
        assert!(!first.active);
        assert_eq!(first.image, a);
        assert!(bank_in(&flash, 0x4_0000).unwrap().active);
        flash[0x4_0000 + 0x100] ^= 1;
        assert!(bank_in(&flash, 0x4_0000).is_none());
        assert!(bank_in(&vec![0xFF; FLASH_LEN], 0).is_none());
    }

    struct Flash(Vec<u8>, Option<[u8; VIA_PACKET]>);

    impl ViaPort for Flash {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            assert_eq!(p[0], 0x03);
            let at = usize::from(p[1]) << 16 | usize::from(p[2]) << 8 | usize::from(p[3]);
            let n = usize::from(p[4]);
            assert!(n <= FLASH_PIECE);
            let mut r = *p;
            r[5..5 + n].copy_from_slice(&self.0[at..at + n]);
            self.1 = Some(r);
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.1.take().map(|r| r.to_vec()))
        }
    }

    #[test]
    fn flash_is_read_in_pieces() {
        let data: Vec<u8> = (0..4000).map(|i| (i * 13) as u8).collect();
        let mut port = Flash(data.clone(), None);
        let mut seen = 0;
        let got = read_flash(&mut port, 100, 1000, |n| seen = n).unwrap();
        assert_eq!(got, data[100..1100]);
        assert_eq!(seen, 1000);
        assert!(read_flash(&mut port, FLASH_LEN - 10, 20, |_| {}).is_err());
    }
}
