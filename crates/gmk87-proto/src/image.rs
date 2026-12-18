//! Image/GIF → 240×135 frames → RGB565 (PROTOCOLO.md §7).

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

/// Pixel bytes of a frame (240 × 135 × 2).
pub const PIXEL_BYTES: usize = DISPLAY_WIDTH * DISPLAY_HEIGHT * 2;
/// Bytes a frame takes up in the upload: pixels + zeros up to 64 KiB.
pub const FRAME_BYTES: usize = 0x1_0000;
/// Delay used for GIF frames with no delay (or under 20 ms), like browsers do.
pub const GIF_FALLBACK_DELAY_MS: u32 = 100;

/// How to fit the image into 240×135.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// Fills the screen and crops the overflow, centered (like reference.py).
    #[default]
    Cover,
    /// Shows the whole image, with black bars.
    Contain,
    /// Stretches to 240×135, without keeping the aspect ratio.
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

/// Loading options.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOptions {
    pub fit: Fit,
    /// If the image has more frames than this, picks evenly spaced frames and sums the
    /// delays, keeping the total duration.
    pub max_frames: Option<usize>,
}

/// Animation ready for the screen: 240×135 frames and the delay of each.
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
    /// Loads PNG, JPG, BMP or GIF (animated or not).
    pub fn load(path: &Path, options: LoadOptions) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| Error::Image(format!("não deu para ler {}: {e}", path.display())))?;
        Self::from_bytes(&bytes, options)
    }

    /// Like [`Self::load`], from the file's bytes.
    pub fn from_bytes(bytes: &[u8], options: LoadOptions) -> Result<Self> {
        let (sources, delays) = decode(bytes, options.max_frames)?;
        let frames = sources.iter().map(|f| fit_frame(f, options.fit)).collect();
        debug!(frames = delays.len(), "imagem carregada");
        Self::from_frames(frames, delays)
    }

    /// Builds from frames already at 240×135.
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

    /// A single-color frame (used for the slot that ends up empty).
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

    /// Total duration of one loop of the animation.
    pub fn duration_ms(&self) -> u64 {
        self.delays_ms.iter().map(|&d| u64::from(d)).sum()
    }

    /// Reduces to at most `max` frames, evenly spaced, keeping the total duration.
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

    /// Frames in RGB565, each [`FRAME_BYTES`] bytes long.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.frames.len() * FRAME_BYTES);
        for f in &self.frames {
            out.extend_from_slice(&encode_frame(f));
        }
        out
    }
}

/// Smallest and largest framing zoom.
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
/// Longest side kept for each source frame, in screens: zoom up to 4× without losing sharpness.
const SOURCE_SCREENS: u32 = 4;

/// How an image goes onto the screen: fit, zoom, offset, rotation and mirroring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    pub fit: Fit,
    /// Relative to the fit size: 1 = as the fit leaves it, 2 = double.
    pub zoom: f32,
    /// Offset of the image center, in screen pixels.
    pub offset: [f32; 2],
    /// Quarter turns clockwise (0–3).
    pub turns: u8,
    /// Mirrored horizontally (after rotating).
    pub mirror: bool,
}

impl Default for Framing {
    fn default() -> Self {
        Self::fit(Fit::default())
    }
}

impl Framing {
    /// Just the fit, with no zoom, offset, rotation or mirroring.
    pub fn fit(fit: Fit) -> Self {
        Self {
            fit,
            zoom: 1.0,
            offset: [0.0, 0.0],
            turns: 0,
            mirror: false,
        }
    }

    /// Changes nothing beyond the fit (gives the same result as [`Animation::load`]).
    pub fn is_plain(&self) -> bool {
        *self == Self::fit(self.fit)
    }
}

/// The frames of a file as they came (up to [`SOURCE_SCREENS`] screens on a side), to frame
/// and crop before turning into an [`Animation`].
#[derive(Clone)]
pub struct Source {
    frames: Vec<RgbaImage>,
    delays_ms: Vec<u32>,
}

impl Source {
    /// Loads PNG, JPG, BMP or GIF (animated or not).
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

    /// Frames already at 240×135 (from a previous upload), to frame again.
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

    /// Width and height of the first frame, as stored.
    pub fn size(&self) -> (u32, u32) {
        self.frames.first().map_or((W, H), RgbaImage::dimensions)
    }

    /// A framed frame, fast and slightly less sharp (for the editor preview).
    pub fn preview(&self, index: usize, framing: &Framing) -> RgbImage {
        let i = index.min(self.frames.len().saturating_sub(1));
        match self.frames.get(i) {
            Some(f) => frame_with(f, framing, FilterType::Triangle),
            None => RgbImage::new(W, H),
        }
    }

    /// The frames in `range` (clamped to what exists), framed.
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

/// Decodes the file: all frames (or `max_frames`, evenly spaced) and the delays.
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

/// Counts a file's frames without storing any (to split the limit between the slots).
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

/// Suggested delay for the keyboard (a single one for both slots): total duration ÷ frames of
/// the animations with more than 1 frame, clamped to 60–65 535 ms. `None` if none is animated.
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

/// A pixel in RGB565.
pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3)
}

/// A 240×135 frame → [`FRAME_BYTES`] bytes: pixels row by row, big-endian RGB565, then zeros.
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

/// [start, end) indices of `max` groups covering `n` frames.
fn group_bounds(n: usize, max: usize) -> Vec<(usize, usize)> {
    (0..max).map(|i| (i * n / max, (i + 1) * n / max)).collect()
}

fn decode_gif(bytes: &[u8], max_frames: Option<usize>) -> Result<(Vec<RgbaImage>, Vec<u32>)> {
    // With a limit, count first so the frames can be chosen without keeping all of them in memory.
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

/// Composites transparency over black and fits into 240×135.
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

/// Composites transparency over black (the image is already 240×135).
fn on_black(img: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(W, H, |x, y| {
        let p = img.get_pixel(x, y);
        let a = u16::from(p[3]);
        let blend = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        Rgb([blend(p[0]), blend(p[1]), blend(p[2])])
    })
}

/// Frames a frame: rotates, mirrors, fits with zoom and offsets. Only the part that shows on
/// the screen is resized, so a large zoom costs no more.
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
    // Where the whole image would sit on the screen.
    let left = (sw - w * sx) / 2.0 + f64::from(framing.offset[0]);
    let top = (sh - h * sy) / 2.0 + f64::from(framing.offset[1]);

    let mut canvas = RgbaImage::from_pixel(W, H, image::Rgba([0, 0, 0, 255]));
    // The piece of the original that shows.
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
        // Square image: with "contain", black bars are left on the sides.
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
        // Frames 0, 2, 5, 7 (start of each group).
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

    /// Left half red, right half blue.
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
        // Half size: black is left at the edges.
        let small = Framing {
            zoom: 0.5,
            ..Framing::default()
        };
        let a = s.animation(0..1, &small).unwrap();
        assert_eq!(a.frames()[0].get_pixel(2, 2), &Rgb([0, 0, 0]));
        assert_eq!(a.frames()[0].get_pixel(100, 67), &Rgb([255, 0, 0]));
        // Pushed 120 px to the right: the red half covers the center.
        let moved = Framing {
            offset: [120.0, 0.0],
            ..Framing::default()
        };
        let b = s.animation(0..1, &moved).unwrap();
        assert_eq!(b.frames()[0].get_pixel(10, 60), &Rgb([0, 0, 0]));
        assert_eq!(b.frames()[0].get_pixel(200, 60), &Rgb([255, 0, 0]));
        // Off-screen: all black, no error.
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
        // Span past the end: what exists is kept.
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
