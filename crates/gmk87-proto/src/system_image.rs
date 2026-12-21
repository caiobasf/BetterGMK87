//! System graphics (pages 0–3 of the image memory): clock background, digits, months,
//! connection and battery icons. Each graphic has an 8-byte header (x0, y0, x1, y1, big-endian;
//! size = x1−x0 by y1−y0) and RGB565 pixels with the high byte first
//! (`docs/HARDWARE_RESEARCH.md`).
//!
//! Here we only read and change a copy in the computer's memory. Writing to the keyboard is a
//! separate matter.

use crate::error::{Error, Result};
use crate::{DISPLAY_HEIGHT, DISPLAY_WIDTH};

/// Size of pages 0–3.
pub const SYSTEM_LEN: usize = 4 * 0x10000;
const HEADER: usize = 8;

pub type Rgb = [u8; 3];

/// A graphic inside the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drawing {
    /// Where the header starts.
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

/// Copy of pages 0–3, with the list of graphics found in it.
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
    /// Reads the copy and finds the graphics by following the headers, like the flasher's `drawings` tool.
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() != SYSTEM_LEN {
            return Err(Error::InvalidValue(format!(
                "drawings copy with {} bytes (expected {SYSTEM_LEN})",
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
            return Err(Error::InvalidValue("no drawing found in the copy".into()));
        }
        Ok(Self { bytes, drawings })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn drawings(&self) -> &[Drawing] {
        &self.drawings
    }

    /// Graphic starting at `offset` (the header).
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

    /// Changes the graphic's position on the screen (header only; the size stays).
    pub fn move_to(&mut self, offset: usize, x: u16, y: u16) -> Result<()> {
        let i = self
            .drawings
            .iter()
            .position(|d| d.offset == offset)
            .ok_or_else(|| Error::InvalidValue(format!("no drawing at {offset:#x}")))?;
        let d = self.drawings[i];
        if usize::from(x + d.width) > DISPLAY_WIDTH || usize::from(y + d.height) > DISPLAY_HEIGHT {
            return Err(Error::InvalidValue(
                "drawing would go off the screen".into(),
            ));
        }
        for (k, v) in [x, y, x + d.width, y + d.height].into_iter().enumerate() {
            self.bytes[offset + 2 * k..offset + 2 * k + 2].copy_from_slice(&v.to_be_bytes());
        }
        self.drawings[i].x = x;
        self.drawings[i].y = y;
        Ok(())
    }

    /// Replaces the colors of all pixels of all graphics.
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

    /// Copies the pixels of `img` (the graphic's size) into it.
    pub fn replace(&mut self, offset: usize, pixels: &[Rgb]) -> Result<()> {
        let d = self
            .at(offset)
            .ok_or_else(|| Error::InvalidValue(format!("no drawing at {offset:#x}")))?;
        if pixels.len() != usize::from(d.width) * usize::from(d.height) {
            return Err(Error::InvalidValue(format!(
                "drawing {offset:#x} is {}x{}",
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
