//! Imagem/GIF → quadros 240×135 → RGB565 (PROTOCOLO.md §7).

use std::fmt;
use std::io::Cursor;
use std::path::Path;
use std::str::FromStr;

use image::codecs::gif::GifDecoder;
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, ImageFormat, ImageReader, Rgb, RgbImage, RgbaImage};
use tracing::debug;

use crate::error::{Error, Result};
use crate::{DISPLAY_HEIGHT, DISPLAY_WIDTH};

const W: u32 = DISPLAY_WIDTH as u32;
const H: u32 = DISPLAY_HEIGHT as u32;

/// Bytes de pixels de um quadro (240 × 135 × 2).
pub const PIXEL_BYTES: usize = DISPLAY_WIDTH * DISPLAY_HEIGHT * 2;
/// Bytes que um quadro ocupa no envio: pixels + zeros até 64 KiB.
pub const FRAME_BYTES: usize = 0x1_0000;
/// Delay usado para quadros de GIF sem delay (ou com menos de 20 ms), como os navegadores.
pub const GIF_FALLBACK_DELAY_MS: u32 = 100;

/// Como encaixar a imagem em 240×135.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// Preenche a tela e corta o que sobra, centralizado (como o reference.py).
    #[default]
    Cover,
    /// Mostra a imagem inteira, com faixas pretas.
    Contain,
    /// Estica para 240×135, sem manter a proporção.
    Stretch,
}

impl FromStr for Fit {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "cover" | "cobrir" => Ok(Self::Cover),
            "contain" | "conter" => Ok(Self::Contain),
            "stretch" | "esticar" => Ok(Self::Stretch),
            other => Err(Error::InvalidValue(format!(
                "ajuste '{other}' (use cover, contain ou stretch)"
            ))),
        }
    }
}

impl fmt::Display for Fit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
            Self::Stretch => "stretch",
        })
    }
}

/// Opções de carregamento.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOptions {
    pub fit: Fit,
    /// Se a imagem tiver mais quadros que isso, escolhe quadros espaçados por igual e soma os
    /// delays, mantendo a duração total.
    pub max_frames: Option<usize>,
}

/// Animação pronta para a tela: quadros 240×135 e o delay de cada um.
#[derive(Clone, PartialEq, Eq)]
pub struct Animation {
    frames: Vec<RgbImage>,
    delays_ms: Vec<u32>,
}

impl fmt::Debug for Animation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Animation")
            .field("frames", &self.frames.len())
            .field("delays_ms", &self.delays_ms)
            .finish()
    }
}

impl Animation {
    /// Carrega PNG, JPG, BMP ou GIF (animado ou não).
    pub fn load(path: &Path, options: LoadOptions) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| Error::Image(format!("não deu para ler {}: {e}", path.display())))?;
        Self::from_bytes(&bytes, options)
    }

    /// Como [`Self::load`], a partir dos bytes do arquivo.
    pub fn from_bytes(bytes: &[u8], options: LoadOptions) -> Result<Self> {
        let format = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| Error::Image(e.to_string()))?
            .format();

        let (sources, delays) = if format == Some(ImageFormat::Gif) {
            decode_gif(bytes, options.max_frames)?
        } else {
            let img = ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .map_err(|e| Error::Image(e.to_string()))?
                .decode()?
                .to_rgba8();
            (vec![img], vec![GIF_FALLBACK_DELAY_MS])
        };

        let frames = sources.iter().map(|f| fit_frame(f, options.fit)).collect();
        debug!(?format, frames = delays.len(), "imagem carregada");
        Self::from_frames(frames, delays)
    }

    /// Monta a partir de quadros já em 240×135.
    pub fn from_frames(frames: Vec<RgbImage>, delays_ms: Vec<u32>) -> Result<Self> {
        if frames.is_empty() {
            return Err(Error::NoFrames);
        }
        if frames.len() != delays_ms.len() {
            return Err(Error::InvalidValue(
                "número de delays diferente do número de quadros".into(),
            ));
        }
        if let Some(f) = frames.iter().find(|f| f.dimensions() != (W, H)) {
            return Err(Error::InvalidValue(format!(
                "quadro {}×{} (precisa ser {W}×{H})",
                f.width(),
                f.height()
            )));
        }
        Ok(Self { frames, delays_ms })
    }

    /// Um quadro de uma cor só (usado para o slot que ficar vazio).
    pub fn solid(color: [u8; 3]) -> Self {
        Self {
            frames: vec![RgbImage::from_pixel(W, H, Rgb(color))],
            delays_ms: vec![GIF_FALLBACK_DELAY_MS],
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn frames(&self) -> &[RgbImage] {
        &self.frames
    }

    pub fn delays_ms(&self) -> &[u32] {
        &self.delays_ms
    }

    /// Duração total de uma volta da animação.
    pub fn duration_ms(&self) -> u64 {
        self.delays_ms.iter().map(|&d| u64::from(d)).sum()
    }

    /// Reduz para no máximo `max` quadros, espaçados por igual, mantendo a duração total.
    pub fn decimate(&mut self, max: usize) {
        let max = max.max(1);
        let n = self.frames.len();
        if n <= max {
            return;
        }
        let groups = group_bounds(n, max);
        let frames = groups
            .iter()
            .map(|&(s, _)| self.frames[s].clone())
            .collect();
        let delays = groups
            .iter()
            .map(|&(s, e)| self.delays_ms[s..e].iter().sum())
            .collect();
        self.frames = frames;
        self.delays_ms = delays;
    }

    /// Quadros em RGB565, cada um com [`FRAME_BYTES`] bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.frames.len() * FRAME_BYTES);
        for f in &self.frames {
            out.extend_from_slice(&encode_frame(f));
        }
        out
    }
}

/// Conta os quadros de um arquivo sem guardar nenhum (para dividir o limite entre os slots).
pub fn count_frames(path: &Path) -> Result<usize> {
    let bytes = std::fs::read(path)
        .map_err(|e| Error::Image(format!("não deu para ler {}: {e}", path.display())))?;
    let format = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| Error::Image(e.to_string()))?
        .format();
    if format != Some(ImageFormat::Gif) {
        return Ok(1);
    }
    let mut n = 0;
    for frame in GifDecoder::new(Cursor::new(&bytes))?.into_frames() {
        frame?;
        n += 1;
    }
    Ok(n)
}

/// Delay sugerido para o teclado (um só para os dois slots): duração total ÷ quadros das
/// animações com mais de 1 quadro, limitado a 60–65 535 ms. `None` se nenhuma for animada.
pub fn suggested_delay_ms(animations: &[&Animation]) -> Option<u16> {
    let animated: Vec<_> = animations.iter().filter(|a| a.len() > 1).collect();
    let frames: u64 = animated.iter().map(|a| a.len() as u64).sum();
    if frames == 0 {
        return None;
    }
    let total: u64 = animated.iter().map(|a| a.duration_ms()).sum();
    let avg = (total + frames / 2) / frames;
    Some(avg.clamp(u64::from(crate::MIN_FRAME_DELAY_MS), u64::from(u16::MAX)) as u16)
}

/// Um pixel em RGB565.
pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3)
}

/// Um quadro 240×135 → [`FRAME_BYTES`] bytes: pixels linha a linha, RGB565 big-endian, e zeros.
pub fn encode_frame(frame: &RgbImage) -> Vec<u8> {
    debug_assert_eq!(frame.dimensions(), (W, H));
    let mut out = vec![0u8; FRAME_BYTES];
    for (i, p) in frame.pixels().enumerate() {
        let v = rgb565(p[0], p[1], p[2]).to_be_bytes();
        out[i * 2] = v[0];
        out[i * 2 + 1] = v[1];
    }
    out
}

/// Índices [início, fim) de `max` grupos que cobrem `n` quadros.
fn group_bounds(n: usize, max: usize) -> Vec<(usize, usize)> {
    (0..max).map(|i| (i * n / max, (i + 1) * n / max)).collect()
}

fn decode_gif(bytes: &[u8], max_frames: Option<usize>) -> Result<(Vec<RgbaImage>, Vec<u32>)> {
    // Com limite, conta primeiro para escolher os quadros sem guardar todos na memória.
    let keep: Option<Vec<(usize, usize)>> = match max_frames {
        Some(max) => {
            let mut n = 0;
            for f in GifDecoder::new(Cursor::new(bytes))?.into_frames() {
                f?;
                n += 1;
            }
            (n > max.max(1)).then(|| group_bounds(n, max.max(1)))
        }
        None => None,
    };

    let mut frames = Vec::new();
    let mut delays = Vec::new();
    let mut group = 0;
    for (i, frame) in GifDecoder::new(Cursor::new(bytes))?
        .into_frames()
        .enumerate()
    {
        let frame = frame?;
        let (num, den) = frame.delay().numer_denom_ms();
        let mut delay = num.checked_div(den).unwrap_or(0);
        if delay < 20 {
            delay = GIF_FALLBACK_DELAY_MS;
        }
        match &keep {
            None => {
                frames.push(frame.into_buffer());
                delays.push(delay);
            }
            Some(groups) => {
                while group < groups.len() && i >= groups[group].1 {
                    group += 1;
                }
                if group >= groups.len() {
                    break;
                }
                if i == groups[group].0 {
                    frames.push(frame.into_buffer());
                    delays.push(delay);
                } else if let Some(last) = delays.last_mut() {
                    *last += delay;
                }
            }
        }
    }
    if frames.is_empty() {
        return Err(Error::NoFrames);
    }
    Ok((frames, delays))
}

/// Compõe a transparência sobre preto e encaixa em 240×135.
fn fit_frame(src: &RgbaImage, fit: Fit) -> RgbImage {
    let (w, h) = src.dimensions();
    let resized = if (w, h) == (W, H) {
        src.clone()
    } else {
        match fit {
            Fit::Stretch => imageops::resize(src, W, H, FilterType::Lanczos3),
            Fit::Cover => {
                let scale = f64::max(f64::from(W) / f64::from(w), f64::from(H) / f64::from(h));
                let nw = ((f64::from(w) * scale).round() as u32).max(W);
                let nh = ((f64::from(h) * scale).round() as u32).max(H);
                let big = imageops::resize(src, nw, nh, FilterType::Lanczos3);
                imageops::crop_imm(&big, (nw - W) / 2, (nh - H) / 2, W, H).to_image()
            }
            Fit::Contain => {
                let scale = f64::min(f64::from(W) / f64::from(w), f64::from(H) / f64::from(h));
                let nw = ((f64::from(w) * scale).round() as u32).clamp(1, W);
                let nh = ((f64::from(h) * scale).round() as u32).clamp(1, H);
                let small = imageops::resize(src, nw, nh, FilterType::Lanczos3);
                let mut canvas = RgbaImage::from_pixel(W, H, image::Rgba([0, 0, 0, 255]));
                imageops::overlay(
                    &mut canvas,
                    &small,
                    i64::from((W - nw) / 2),
                    i64::from((H - nh) / 2),
                );
                canvas
            }
        }
    };

    RgbImage::from_fn(W, H, |x, y| {
        let p = resized.get_pixel(x, y);
        let a = u16::from(p[3]);
        let blend = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        Rgb([blend(p[0]), blend(p[1]), blend(p[2])])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba};

    fn png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba(color));
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    fn gif(frames: usize, delay_ms: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            for i in 0..frames {
                let img = RgbaImage::from_pixel(32, 18, Rgba([(i * 10) as u8, 0, 0, 255]));
                enc.encode_frame(Frame::from_parts(
                    img,
                    0,
                    0,
                    Delay::from_numer_denom_ms(delay_ms, 1),
                ))
                .unwrap();
            }
        }
        out
    }

    #[test]
    fn rgb565_matches_captures() {
        assert_eq!(rgb565(0xff, 0, 0), 0xf800);
        assert_eq!(rgb565(0, 0xff, 0), 0x07e0);
        assert_eq!(rgb565(0, 0, 0xff), 0x001f);
        assert_eq!(rgb565(0xff, 0xff, 0xff), 0xffff);
    }

    #[test]
    fn frame_is_big_endian_row_major_and_zero_padded() {
        let mut img = RgbImage::new(W, H);
        img.put_pixel(1, 0, Rgb([0xff, 0, 0]));
        img.put_pixel(0, 1, Rgb([0, 0, 0xff]));
        let bytes = encode_frame(&img);
        assert_eq!(bytes.len(), FRAME_BYTES);
        assert_eq!(&bytes[2..4], &[0xf8, 0x00]);
        assert_eq!(&bytes[480..482], &[0x00, 0x1f]);
        assert!(bytes[PIXEL_BYTES..].iter().all(|&b| b == 0));
    }

    #[test]
    fn static_png_becomes_one_frame() {
        let a = Animation::from_bytes(&png(480, 270, [255, 255, 255, 255]), LoadOptions::default())
            .unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a.frames()[0].dimensions(), (W, H));
    }

    #[test]
    fn transparency_is_composited_on_black() {
        let a =
            Animation::from_bytes(&png(W, H, [200, 100, 50, 0]), LoadOptions::default()).unwrap();
        assert_eq!(a.frames()[0].get_pixel(10, 10), &Rgb([0, 0, 0]));
    }

    #[test]
    fn contain_letterboxes_with_black() {
        // Imagem quadrada: em "contain" sobra faixa preta dos lados.
        let opts = LoadOptions {
            fit: Fit::Contain,
            ..Default::default()
        };
        let a = Animation::from_bytes(&png(100, 100, [255, 255, 255, 255]), opts).unwrap();
        let f = &a.frames()[0];
        assert_eq!(f.get_pixel(0, 67), &Rgb([0, 0, 0]));
        assert_eq!(f.get_pixel(120, 67), &Rgb([255, 255, 255]));
    }

    #[test]
    fn cover_fills_the_screen() {
        let a = Animation::from_bytes(&png(100, 100, [255, 255, 255, 255]), LoadOptions::default())
            .unwrap();
        let f = &a.frames()[0];
        assert_eq!(f.get_pixel(0, 0), &Rgb([255, 255, 255]));
        assert_eq!(f.get_pixel(239, 134), &Rgb([255, 255, 255]));
    }

    #[test]
    fn gif_frames_and_delays() {
        let a = Animation::from_bytes(&gif(5, 80), LoadOptions::default()).unwrap();
        assert_eq!(a.len(), 5);
        assert_eq!(a.delays_ms(), &[80; 5]);
        assert_eq!(a.duration_ms(), 400);
    }

    #[test]
    fn gif_without_delay_uses_fallback() {
        let a = Animation::from_bytes(&gif(2, 0), LoadOptions::default()).unwrap();
        assert_eq!(a.delays_ms(), &[GIF_FALLBACK_DELAY_MS; 2]);
    }

    #[test]
    fn max_frames_keeps_total_duration() {
        let opts = LoadOptions {
            max_frames: Some(4),
            ..Default::default()
        };
        let a = Animation::from_bytes(&gif(10, 50), opts).unwrap();
        assert_eq!(a.len(), 4);
        assert_eq!(a.duration_ms(), 500);
        // Quadros 0, 2, 5, 7 (início de cada grupo).
        let reds: Vec<u8> = a.frames().iter().map(|f| f.get_pixel(0, 0)[0]).collect();
        assert_eq!(reds, vec![0, 20, 50, 70]);
    }

    #[test]
    fn decimate_matches_max_frames() {
        let mut a = Animation::from_bytes(&gif(10, 50), LoadOptions::default()).unwrap();
        a.decimate(4);
        let b = Animation::from_bytes(
            &gif(10, 50),
            LoadOptions {
                max_frames: Some(4),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn suggested_delay_ignores_static_images() {
        let gif5 = Animation::from_bytes(&gif(5, 80), LoadOptions::default()).unwrap();
        let still = Animation::solid([0, 0, 0]);
        assert_eq!(suggested_delay_ms(&[&gif5, &still]), Some(80));
        assert_eq!(suggested_delay_ms(&[&still]), None);
        let fast = Animation::from_bytes(&gif(3, 30), LoadOptions::default()).unwrap();
        assert_eq!(suggested_delay_ms(&[&fast]), Some(60));
    }

    #[test]
    fn rejects_wrong_frame_size() {
        assert!(Animation::from_frames(vec![RgbImage::new(10, 10)], vec![100]).is_err());
        assert!(matches!(
            Animation::from_frames(vec![], vec![]),
            Err(Error::NoFrames)
        ));
    }

    #[test]
    fn fit_parsing() {
        assert_eq!("cobrir".parse::<Fit>().unwrap(), Fit::Cover);
        assert_eq!("contain".parse::<Fit>().unwrap(), Fit::Contain);
        assert_eq!("stretch".parse::<Fit>().unwrap(), Fit::Stretch);
        assert!("x".parse::<Fit>().is_err());
    }
}
