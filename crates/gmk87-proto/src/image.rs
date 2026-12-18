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
        let (sources, delays) = decode(bytes, options.max_frames)?;
        let frames = sources.iter().map(|f| fit_frame(f, options.fit)).collect();
        debug!(frames = delays.len(), "imagem carregada");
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

/// Menor e maior zoom do enquadramento.
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
/// Lado maior guardado de cada quadro original, em telas: zoom até 4× sem perder nitidez.
const SOURCE_SCREENS: u32 = 4;

/// Como uma imagem vai para a tela: encaixe, zoom, deslocamento, giro e espelho.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    pub fit: Fit,
    /// Sobre o tamanho do encaixe: 1 = como o encaixe deixa, 2 = o dobro.
    pub zoom: f32,
    /// Deslocamento do centro da imagem, em pixels da tela.
    pub offset: [f32; 2],
    /// Quartos de volta no sentido horário (0–3).
    pub turns: u8,
    /// Espelhada na horizontal (depois de girar).
    pub mirror: bool,
}

impl Default for Framing {
    fn default() -> Self {
        Self::fit(Fit::default())
    }
}

impl Framing {
    /// Só o encaixe, sem zoom, deslocamento, giro ou espelho.
    pub fn fit(fit: Fit) -> Self {
        Self {
            fit,
            zoom: 1.0,
            offset: [0.0, 0.0],
            turns: 0,
            mirror: false,
        }
    }

    /// Não muda nada além do encaixe (dá o mesmo resultado de [`Animation::load`]).
    pub fn is_plain(&self) -> bool {
        *self == Self::fit(self.fit)
    }
}

/// Os quadros de um arquivo como vieram (até [`SOURCE_SCREENS`] telas de lado), para enquadrar
/// e cortar antes de virar uma [`Animation`].
#[derive(Clone)]
pub struct Source {
    frames: Vec<RgbaImage>,
    delays_ms: Vec<u32>,
}

impl Source {
    /// Carrega PNG, JPG, BMP ou GIF (animado ou não).
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| Error::Image(format!("não deu para ler {}: {e}", path.display())))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let (frames, delays_ms) = decode(bytes, None)?;
        let limit = (W * SOURCE_SCREENS, H * SOURCE_SCREENS);
        let frames = frames
            .into_iter()
            .map(|f| {
                let (w, h) = f.dimensions();
                if w <= limit.0 && h <= limit.1 {
                    return f;
                }
                let scale = f64::min(
                    f64::from(limit.0) / f64::from(w),
                    f64::from(limit.1) / f64::from(h),
                );
                let nw = ((f64::from(w) * scale).round() as u32).max(1);
                let nh = ((f64::from(h) * scale).round() as u32).max(1);
                imageops::resize(&f, nw, nh, FilterType::Triangle)
            })
            .collect();
        Ok(Self { frames, delays_ms })
    }

    /// Quadros já em 240×135 (de um envio anterior), para enquadrar de novo.
    pub fn from_animation(animation: &Animation) -> Self {
        let frames = animation
            .frames()
            .iter()
            .map(|f| image::DynamicImage::ImageRgb8(f.clone()).to_rgba8())
            .collect();
        Self {
            frames,
            delays_ms: animation.delays_ms().to_vec(),
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn delays_ms(&self) -> &[u32] {
        &self.delays_ms
    }

    /// Largura e altura do primeiro quadro, como guardado.
    pub fn size(&self) -> (u32, u32) {
        self.frames.first().map_or((W, H), RgbaImage::dimensions)
    }

    /// Um quadro enquadrado, rápido e um pouco menos nítido (para a prévia do editor).
    pub fn preview(&self, index: usize, framing: &Framing) -> RgbImage {
        let i = index.min(self.frames.len().saturating_sub(1));
        match self.frames.get(i) {
            Some(f) => frame_with(f, framing, FilterType::Triangle),
            None => RgbImage::new(W, H),
        }
    }

    /// Os quadros `range` (limitado ao que existe), enquadrados.
    pub fn animation(&self, range: std::ops::Range<usize>, framing: &Framing) -> Result<Animation> {
        let end = range.end.min(self.frames.len());
        let start = range.start.min(end.saturating_sub(1));
        let frames = self.frames[start..end]
            .iter()
            .map(|f| frame_with(f, framing, FilterType::Lanczos3))
            .collect();
        Animation::from_frames(frames, self.delays_ms[start..end].to_vec())
    }
}

/// Decodifica o arquivo: todos os quadros (ou `max_frames`, espaçados) e os delays.
fn decode(bytes: &[u8], max_frames: Option<usize>) -> Result<(Vec<RgbaImage>, Vec<u32>)> {
    let format = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| Error::Image(e.to_string()))?
        .format();
    if format == Some(ImageFormat::Gif) {
        return decode_gif(bytes, max_frames);
    }
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| Error::Image(e.to_string()))?
        .decode()?
        .to_rgba8();
    Ok((vec![img], vec![GIF_FALLBACK_DELAY_MS]))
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

    on_black(&resized)
}

/// Compõe a transparência sobre preto (a imagem já tem 240×135).
fn on_black(img: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(W, H, |x, y| {
        let p = img.get_pixel(x, y);
        let a = u16::from(p[3]);
        let blend = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        Rgb([blend(p[0]), blend(p[1]), blend(p[2])])
    })
}

/// Enquadra um quadro: gira, espelha, encaixa com zoom e desloca. Só a parte que aparece na
/// tela é redimensionada, então zoom grande não custa mais.
fn frame_with(src: &RgbaImage, framing: &Framing, filter: FilterType) -> RgbImage {
    if framing.is_plain() {
        return fit_frame(src, framing.fit);
    }
    let mut img = match framing.turns % 4 {
        1 => imageops::rotate90(src),
        2 => imageops::rotate180(src),
        3 => imageops::rotate270(src),
        _ => src.clone(),
    };
    if framing.mirror {
        imageops::flip_horizontal_in_place(&mut img);
    }
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let (sw, sh) = (f64::from(W), f64::from(H));
    let (bx, by) = (sw / w, sh / h);
    let (sx, sy) = match framing.fit {
        Fit::Stretch => (bx, by),
        Fit::Cover => (bx.max(by), bx.max(by)),
        Fit::Contain => (bx.min(by), bx.min(by)),
    };
    let zoom = f64::from(framing.zoom.clamp(MIN_ZOOM, MAX_ZOOM));
    let (sx, sy) = (sx * zoom, sy * zoom);
    // Onde a imagem inteira ficaria na tela.
    let left = (sw - w * sx) / 2.0 + f64::from(framing.offset[0]);
    let top = (sh - h * sy) / 2.0 + f64::from(framing.offset[1]);

    let mut canvas = RgbaImage::from_pixel(W, H, image::Rgba([0, 0, 0, 255]));
    // Pedaço do original que aparece.
    let x0 = ((0.0 - left) / sx).floor().clamp(0.0, w) as u32;
    let y0 = ((0.0 - top) / sy).floor().clamp(0.0, h) as u32;
    let x1 = ((sw - left) / sx).ceil().clamp(0.0, w) as u32;
    let y1 = ((sh - top) / sy).ceil().clamp(0.0, h) as u32;
    if x1 > x0 && y1 > y0 {
        let part = imageops::crop_imm(&img, x0, y0, x1 - x0, y1 - y0).to_image();
        let pw = ((f64::from(x1 - x0) * sx).round() as u32).max(1);
        let ph = ((f64::from(y1 - y0) * sy).round() as u32).max(1);
        let scaled = imageops::resize(&part, pw, ph, filter);
        let px = (left + f64::from(x0) * sx).round() as i64;
        let py = (top + f64::from(y0) * sy).round() as i64;
        imageops::overlay(&mut canvas, &scaled, px, py);
    }
    on_black(&canvas)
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

    /// Metade esquerda vermelha, direita azul.
    fn halves(w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_fn(w, h, |x, _| {
            if x < w / 2 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn plain_framing_matches_load() {
        let bytes = halves(320, 200);
        for fit in [Fit::Cover, Fit::Contain, Fit::Stretch] {
            let a = Animation::from_bytes(
                &bytes,
                LoadOptions {
                    fit,
                    ..Default::default()
                },
            )
            .unwrap();
            let s = Source::from_bytes(&bytes).unwrap();
            assert_eq!(s.animation(0..1, &Framing::fit(fit)).unwrap(), a, "{fit}");
        }
    }

    #[test]
    fn mirror_and_half_turn_swap_sides() {
        let s = Source::from_bytes(&halves(W, H)).unwrap();
        let red = Rgb([255, 0, 0]);
        let blue = Rgb([0, 0, 255]);
        let plain = s.animation(0..1, &Framing::default()).unwrap();
        assert_eq!(plain.frames()[0].get_pixel(10, 60), &red);
        for f in [
            Framing {
                mirror: true,
                ..Framing::default()
            },
            Framing {
                turns: 2,
                ..Framing::default()
            },
        ] {
            let a = s.animation(0..1, &f).unwrap();
            assert_eq!(a.frames()[0].get_pixel(10, 60), &blue);
            assert_eq!(a.frames()[0].get_pixel(230, 60), &red);
        }
    }

    #[test]
    fn zoom_and_offset_move_the_image() {
        let s = Source::from_bytes(&halves(W, H)).unwrap();
        // Metade do tamanho: sobra preto nas bordas.
        let small = Framing {
            zoom: 0.5,
            ..Framing::default()
        };
        let a = s.animation(0..1, &small).unwrap();
        assert_eq!(a.frames()[0].get_pixel(2, 2), &Rgb([0, 0, 0]));
        assert_eq!(a.frames()[0].get_pixel(100, 67), &Rgb([255, 0, 0]));
        // Empurrada 120 px para a direita: a metade vermelha cobre o centro.
        let moved = Framing {
            offset: [120.0, 0.0],
            ..Framing::default()
        };
        let b = s.animation(0..1, &moved).unwrap();
        assert_eq!(b.frames()[0].get_pixel(10, 60), &Rgb([0, 0, 0]));
        assert_eq!(b.frames()[0].get_pixel(200, 60), &Rgb([255, 0, 0]));
        // Fora da tela: tudo preto, sem erro.
        let gone = Framing {
            offset: [1000.0, 0.0],
            ..Framing::default()
        };
        let c = s.animation(0..1, &gone).unwrap();
        assert!(c.frames()[0].pixels().all(|p| p == &Rgb([0, 0, 0])));
    }

    #[test]
    fn range_cuts_the_gif() {
        let s = Source::from_bytes(&gif(10, 50)).unwrap();
        let a = s.animation(3..7, &Framing::default()).unwrap();
        assert_eq!(a.len(), 4);
        assert_eq!(a.frames()[0].get_pixel(0, 0)[0], 30);
        assert_eq!(a.duration_ms(), 200);
        // Trecho além do fim: fica o que existe.
        assert_eq!(s.animation(8..50, &Framing::default()).unwrap().len(), 2);
        assert_eq!(s.animation(20..30, &Framing::default()).unwrap().len(), 1);
    }

    #[test]
    fn big_sources_are_kept_small() {
        let s = Source::from_bytes(&png(4000, 1000, [255, 255, 255, 255])).unwrap();
        assert_eq!(s.size(), (W * SOURCE_SCREENS, 240));
    }

    #[test]
    fn fit_parsing() {
        assert_eq!("cobrir".parse::<Fit>().unwrap(), Fit::Cover);
        assert_eq!("contain".parse::<Fit>().unwrap(), Fit::Contain);
        assert_eq!("stretch".parse::<Fit>().unwrap(), Fit::Stretch);
        assert!("x".parse::<Fit>().is_err());
    }
}
