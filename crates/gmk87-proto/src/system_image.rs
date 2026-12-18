//! Desenhos do sistema (páginas 0–3 da memória de imagens): fundo do relógio, algarismos, meses,
//! ícones de conexão e bateria. Cada desenho tem 8 bytes de cabeçalho (x0, y0, x1, y1, big-endian;
//! tamanho = x1−x0 por y1−y0) e os pixels em RGB565 com o byte alto primeiro
//! (`docs/PESQUISA_HARDWARE.md`).
//!
//! Aqui só se lê e se muda uma cópia na memória do computador. Gravar no teclado é outro assunto.

use crate::error::{Error, Result};
use crate::{DISPLAY_HEIGHT, DISPLAY_WIDTH};

/// Tamanho das páginas 0–3.
pub const SYSTEM_LEN: usize = 4 * 0x10000;
const HEADER: usize = 8;

pub type Rgb = [u8; 3];

/// Um desenho dentro da cópia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drawing {
    /// Onde começa o cabeçalho.
    pub offset: usize,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Drawing {
    fn pixels_at(&self) -> usize {
        self.offset + HEADER
    }

    fn end(&self) -> usize {
        self.pixels_at() + usize::from(self.width) * usize::from(self.height) * 2
    }
}

/// Cópia das páginas 0–3, com a lista de desenhos achada nela.
#[derive(Clone, PartialEq, Eq)]
pub struct SystemImage {
    bytes: Vec<u8>,
    drawings: Vec<Drawing>,
}

impl std::fmt::Debug for SystemImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemImage")
            .field("drawings", &self.drawings.len())
            .finish()
    }
}

pub fn rgb565(c: Rgb) -> u16 {
    (u16::from(c[0]) >> 3) << 11 | (u16::from(c[1]) >> 2) << 5 | u16::from(c[2]) >> 3
}

pub fn from_rgb565(v: u16) -> Rgb {
    let r = (v >> 11) as u32 * 255 / 31;
    let g = (v >> 5 & 63) as u32 * 255 / 63;
    let b = (v & 31) as u32 * 255 / 31;
    [r as u8, g as u8, b as u8]
}

impl SystemImage {
    /// Lê a cópia e acha os desenhos seguindo os cabeçalhos, como `ver_desenhos.py`.
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() != SYSTEM_LEN {
            return Err(Error::InvalidValue(format!(
                "cópia dos desenhos com {} bytes (esperado {SYSTEM_LEN})",
                bytes.len()
            )));
        }
        let mut drawings = Vec::new();
        let mut p = 0;
        while p + HEADER <= bytes.len() {
            let word = |i: usize| u16::from_be_bytes([bytes[p + i], bytes[p + i + 1]]);
            let (x0, y0, x1, y1) = (word(0), word(2), word(4), word(6));
            let fits = u32::from(x0) + 8 <= u32::from(x1)
                && usize::from(x1) <= DISPLAY_WIDTH
                && u32::from(y0) + 8 <= u32::from(y1)
                && usize::from(y1) <= DISPLAY_HEIGHT;
            if !fits {
                p += HEADER;
                continue;
            }
            let d = Drawing {
                offset: p,
                x: x0,
                y: y0,
                width: x1 - x0,
                height: y1 - y0,
            };
            if d.end() > bytes.len() {
                break;
            }
            drawings.push(d);
            p = d.end();
        }
        if drawings.is_empty() {
            return Err(Error::InvalidValue(
                "nenhum desenho encontrado na cópia".into(),
            ));
        }
        Ok(Self { bytes, drawings })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn drawings(&self) -> &[Drawing] {
        &self.drawings
    }

    /// Desenho que começa em `offset` (o cabeçalho).
    pub fn at(&self, offset: usize) -> Option<Drawing> {
        self.drawings.iter().copied().find(|d| d.offset == offset)
    }

    pub fn pixel(&self, d: &Drawing, x: u16, y: u16) -> Rgb {
        let i = d.pixels_at() + (usize::from(y) * usize::from(d.width) + usize::from(x)) * 2;
        from_rgb565(u16::from_be_bytes([self.bytes[i], self.bytes[i + 1]]))
    }

    pub fn set_pixel(&mut self, d: &Drawing, x: u16, y: u16, c: Rgb) {
        let i = d.pixels_at() + (usize::from(y) * usize::from(d.width) + usize::from(x)) * 2;
        self.bytes[i..i + 2].copy_from_slice(&rgb565(c).to_be_bytes());
    }

    /// Muda o lugar do desenho na tela (só o cabeçalho; o tamanho fica).
    pub fn move_to(&mut self, offset: usize, x: u16, y: u16) -> Result<()> {
        let i = self
            .drawings
            .iter()
            .position(|d| d.offset == offset)
            .ok_or_else(|| Error::InvalidValue(format!("sem desenho em {offset:#x}")))?;
        let d = self.drawings[i];
        if usize::from(x + d.width) > DISPLAY_WIDTH || usize::from(y + d.height) > DISPLAY_HEIGHT {
            return Err(Error::InvalidValue("desenho sairia da tela".into()));
        }
        for (k, v) in [x, y, x + d.width, y + d.height].into_iter().enumerate() {
            self.bytes[offset + 2 * k..offset + 2 * k + 2].copy_from_slice(&v.to_be_bytes());
        }
        self.drawings[i].x = x;
        self.drawings[i].y = y;
        Ok(())
    }

    /// Troca as cores de todos os pixels de todos os desenhos.
    pub fn map_colors(&mut self, mut f: impl FnMut(&Drawing, Rgb) -> Rgb) {
        for d in self.drawings.clone() {
            for y in 0..d.height {
                for x in 0..d.width {
                    let c = self.pixel(&d, x, y);
                    let n = f(&d, c);
                    if n != c {
                        self.set_pixel(&d, x, y, n);
                    }
                }
            }
        }
    }

    /// Copia os pixels de `img` (do tamanho do desenho) para ele.
    pub fn replace(&mut self, offset: usize, pixels: &[Rgb]) -> Result<()> {
        let d = self
            .at(offset)
            .ok_or_else(|| Error::InvalidValue(format!("sem desenho em {offset:#x}")))?;
        if pixels.len() != usize::from(d.width) * usize::from(d.height) {
            return Err(Error::InvalidValue(format!(
                "desenho {offset:#x} tem {}×{}",
                d.width, d.height
            )));
        }
        for (k, c) in pixels.iter().enumerate() {
            let (x, y) = (k % usize::from(d.width), k / usize::from(d.width));
            self.set_pixel(&d, x as u16, y as u16, *c);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut b = vec![0xFF; SYSTEM_LEN];
        let mut put = |p: usize, x0: u16, y0: u16, w: u16, h: u16, c: u16| {
            for (k, v) in [x0, y0, x0 + w, y0 + h].into_iter().enumerate() {
                b[p + 2 * k..p + 2 * k + 2].copy_from_slice(&v.to_be_bytes());
            }
            for i in 0..usize::from(w) * usize::from(h) {
                b[p + 8 + 2 * i..p + 10 + 2 * i].copy_from_slice(&c.to_be_bytes());
            }
            p + 8 + usize::from(w) * usize::from(h) * 2
        };
        let next = put(0, 0, 0, 240, 135, rgb565([0, 117, 148]));
        put(next, 10, 20, 32, 56, rgb565([198, 255, 247]));
        b
    }

    #[test]
    fn finds_drawings_and_round_trips_pixels() {
        let mut img = SystemImage::parse(sample()).unwrap();
        assert_eq!(img.drawings().len(), 2);
        let digit = img.drawings()[1];
        assert_eq!(
            (digit.x, digit.y, digit.width, digit.height),
            (10, 20, 32, 56)
        );
        img.set_pixel(&digit, 3, 4, [255, 0, 0]);
        assert_eq!(img.pixel(&digit, 3, 4), [255, 0, 0]);
        img.move_to(digit.offset, 50, 60).unwrap();
        let again = SystemImage::parse(img.bytes().to_vec()).unwrap();
        assert_eq!(again.drawings()[1].x, 50);
        assert!(img.move_to(digit.offset, 230, 0).is_err());
    }

    #[test]
    fn wrong_size_is_refused() {
        assert!(SystemImage::parse(vec![0; 10]).is_err());
    }
}
