//! Image/GIF to 240×135 frames to RGB565.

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

pub const PIXEL_BYTES: usize = DISPLAY_WIDTH * DISPLAY_HEIGHT * 2;
/// Size of a frame in the upload: pixels padded with zeros to 64 KiB.
pub const FRAME_BYTES: usize = 0x1_0000;
/// For GIF frames with no delay or under 20 ms, like browsers do.
pub const GIF_FALLBACK_DELAY_MS: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// Fills the screen, crops the overflow, centered.
    #[default]
    Cover,
    /// Whole image with black bars.
    Contain,
    /// Ignores the aspect ratio.
    Stretch,
}

impl FromStr for Fit {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "cover" => Ok(Self::Cover),
            "contain" => Ok(Self::Contain),
            "stretch" => Ok(Self::Stretch),
            other => Err(Error::InvalidValue(format!(
                "fit '{other}' (use cover, contain or stretch)"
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

#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOptions {
    pub fit: Fit,
    /// Above this, picks evenly spaced frames and sums the delays (same total duration).
    pub max_frames: Option<usize>,
}

/// 240×135 frames and the delay of each.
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
    /// PNG, JPG, BMP or GIF (animated or not).
    pub fn load(path: &Path, options: LoadOptions) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| Error::Image(format!("could not read {}: {e}", path.display())))?;
        Self::from_bytes(&bytes, options)
    }

    pub fn from_bytes(bytes: &[u8], options: LoadOptions) -> Result<Self> {
        let (sources, delays) = decode(bytes, options.max_frames)?;
        let frames = sources.iter().map(|f| fit_frame(f, options.fit)).collect();
        debug!(frames = delays.len(), "image loaded");
        Self::from_frames(frames, delays)
    }

    /// Frames must already be 240×135.
    pub fn from_frames(frames: Vec<RgbImage>, delays_ms: Vec<u32>) -> Result<Self> {
        if frames.is_empty() {
            return Err(Error::NoFrames);
        }
        if frames.len() != delays_ms.len() {
            return Err(Error::InvalidValue(
                "number of delays differs from the number of frames".into(),
            ));
        }
        if let Some(f) = frames.iter().find(|f| f.dimensions() != (W, H)) {
            return Err(Error::InvalidValue(format!(
                "frame {}x{} (must be {W}x{H})",
                f.width(),
                f.height()
            )));
        }
        Ok(Self { frames, delays_ms })
    }

    /// Single-color frame, for a slot that ends up empty.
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

    pub fn duration_ms(&self) -> u64 {
        self.delays_ms.iter().map(|&d| u64::from(d)).sum()
    }

    /// Keeps at most `max` evenly spaced frames and the total duration.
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

    /// RGB565, [`FRAME_BYTES`] per frame.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.frames.len() * FRAME_BYTES);
        for f in &self.frames {
            out.extend_from_slice(&encode_frame(f));
        }
        out
    }
}

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;
/// Longest side kept per source frame, in screens: allows 4× zoom without losing sharpness.
const SOURCE_SCREENS: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    pub fit: Fit,
    /// Relative to the fit size (1 = as fitted).
    pub zoom: f32,
    /// Image center offset, in screen pixels.
    pub offset: [f32; 2],
    /// Quarter turns clockwise (0-3).
    pub turns: u8,
    /// Applied after rotating.
    pub mirror: bool,
    /// Painted over the image, in screen pixels: left, top, right and bottom.
    pub border: [u8; 4],
    /// Color of the border and of what the image does not cover.
    pub background: [u8; 3],
    /// From -100 to 100; 0 leaves the image as it is.
    pub brightness: i8,
    pub contrast: i8,
    pub saturation: i8,
}

/// Widest border on each side, in screen pixels.
pub const MAX_BORDER: u8 = 60;

impl Default for Framing {
    fn default() -> Self {
        Self::fit(Fit::default())
    }
}

impl Framing {
    pub fn fit(fit: Fit) -> Self {
        Self {
            fit,
            zoom: 1.0,
            offset: [0.0, 0.0],
            turns: 0,
            mirror: false,
            border: [0; 4],
            background: [0; 3],
            brightness: 0,
            contrast: 0,
            saturation: 0,
        }
    }

    /// Nothing beyond the fit (same result as [`Animation::load`]).
    pub fn is_plain(&self) -> bool {
        *self == Self::fit(self.fit)
    }
}

/// Source frames (shrunk to [`SOURCE_SCREENS`] screens a side), framed later into an [`Animation`].
#[derive(Clone)]
pub struct Source {
    frames: Vec<RgbaImage>,
    delays_ms: Vec<u32>,
}

impl Source {
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|e| Error::Image(format!("could not read {}: {e}", path.display())))?;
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

    /// From a previous upload's 240×135 frames.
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

    /// First frame, as stored.
    pub fn size(&self) -> (u32, u32) {
        self.frames.first().map_or((W, H), RgbaImage::dimensions)
    }

    /// Faster, slightly less sharp: for the editor preview.
    pub fn preview(&self, index: usize, framing: &Framing) -> RgbImage {
        let i = index.min(self.frames.len().saturating_sub(1));
        match self.frames.get(i) {
            Some(f) => frame_with(f, framing, FilterType::Triangle),
            None => RgbImage::new(W, H),
        }
    }

    /// `range` is clamped to the frames that exist.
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

/// Counts frames without keeping them.
pub fn count_frames(path: &Path) -> Result<usize> {
    let bytes = std::fs::read(path)
        .map_err(|e| Error::Image(format!("could not read {}: {e}", path.display())))?;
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

/// One delay for both slots: mean over the animated inputs, clamped to the valid range.
/// `None` if none is animated.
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

pub fn rgb565(r: u8, g: u8, b: u8) -> u16 {
    (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3)
}

/// Row by row, big-endian RGB565, zero-padded to [`FRAME_BYTES`].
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

/// `[start, end)` of `max` groups covering `n` frames.
fn group_bounds(n: usize, max: usize) -> Vec<(usize, usize)> {
    (0..max).map(|i| (i * n / max, (i + 1) * n / max)).collect()
}

fn decode_gif(bytes: &[u8], max_frames: Option<usize>) -> Result<(Vec<RgbaImage>, Vec<u32>)> {
    // With a limit, count first so not every frame has to stay in memory.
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

    on_color(&resized, [0; 3])
}

/// Transparency composites over `back`.
fn on_color(img: &RgbaImage, back: [u8; 3]) -> RgbImage {
    RgbImage::from_fn(W, H, |x, y| {
        let p = img.get_pixel(x, y);
        let a = u32::from(p[3]);
        Rgb(std::array::from_fn(|i| {
            ((u32::from(p[i]) * a + u32::from(back[i]) * (255 - a) + 127) / 255) as u8
        }))
    })
}

/// Brightness, contrast and saturation, over the image only (not the background).
fn adjust(img: &mut RgbaImage, framing: &Framing) {
    if (framing.brightness, framing.contrast, framing.saturation) == (0, 0, 0) {
        return;
    }
    let part = |v: i8| f32::from(v.clamp(-100, 100)) / 100.0;
    let light = part(framing.brightness) * 128.0;
    // Up to 3x; at -100 the image is a flat gray.
    let gain = |v: i8| 1.0 + part(v) * if v > 0 { 2.0 } else { 1.0 };
    let (contrast, saturation) = (gain(framing.contrast), gain(framing.saturation));
    for p in img.pixels_mut() {
        let c: [f32; 3] = std::array::from_fn(|i| f32::from(p[i]));
        let gray = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        for i in 0..3 {
            let v = gray + (c[i] - gray) * saturation;
            p[i] = ((v - 128.0) * contrast + 128.0 + light).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn paint_border(img: &mut RgbImage, framing: &Framing) {
    let [left, top, right, bottom] = framing.border.map(|b| u32::from(b.min(MAX_BORDER)));
    if left + top + right + bottom == 0 {
        return;
    }
    for (x, y, p) in img.enumerate_pixels_mut() {
        if x < left || y < top || x >= W - right || y >= H - bottom {
            *p = Rgb(framing.background);
        }
    }
}

/// Resizes only the visible part, so a large zoom costs no more.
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
    let left = (sw - w * sx) / 2.0 + f64::from(framing.offset[0]);
    let top = (sh - h * sy) / 2.0 + f64::from(framing.offset[1]);

    let [r, g, b] = framing.background;
    let mut canvas = RgbaImage::from_pixel(W, H, image::Rgba([r, g, b, 255]));
    let x0 = ((0.0 - left) / sx).floor().clamp(0.0, w) as u32;
    let y0 = ((0.0 - top) / sy).floor().clamp(0.0, h) as u32;
    let x1 = ((sw - left) / sx).ceil().clamp(0.0, w) as u32;
    let y1 = ((sh - top) / sy).ceil().clamp(0.0, h) as u32;
    if x1 > x0 && y1 > y0 {
        let part = imageops::crop_imm(&img, x0, y0, x1 - x0, y1 - y0).to_image();
        let pw = ((f64::from(x1 - x0) * sx).round() as u32).max(1);
        let ph = ((f64::from(y1 - y0) * sy).round() as u32).max(1);
        let mut scaled = imageops::resize(&part, pw, ph, filter);
        adjust(&mut scaled, framing);
        let px = (left + f64::from(x0) * sx).round() as i64;
        let py = (top + f64::from(y0) * sy).round() as i64;
        imageops::overlay(&mut canvas, &scaled, px, py);
    }
    let mut out = on_color(&canvas, framing.background);
    paint_border(&mut out, framing);
    out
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
        let small = Framing {
            zoom: 0.5,
            ..Framing::default()
        };
        let a = s.animation(0..1, &small).unwrap();
        assert_eq!(a.frames()[0].get_pixel(2, 2), &Rgb([0, 0, 0]));
        assert_eq!(a.frames()[0].get_pixel(100, 67), &Rgb([255, 0, 0]));
        let moved = Framing {
            offset: [120.0, 0.0],
            ..Framing::default()
        };
        let b = s.animation(0..1, &moved).unwrap();
        assert_eq!(b.frames()[0].get_pixel(10, 60), &Rgb([0, 0, 0]));
        assert_eq!(b.frames()[0].get_pixel(200, 60), &Rgb([255, 0, 0]));
        let gone = Framing {
            offset: [1000.0, 0.0],
            ..Framing::default()
        };
        let c = s.animation(0..1, &gone).unwrap();
        assert!(c.frames()[0].pixels().all(|p| p == &Rgb([0, 0, 0])));
    }

    #[test]
    fn border_and_background_use_the_chosen_color() {
        let s = Source::from_bytes(&png(W, H, [255, 255, 255, 255])).unwrap();
        let f = Framing {
            border: [10, 0, 0, 20],
            background: [0, 80, 160],
            ..Framing::default()
        };
        let a = s.animation(0..1, &f).unwrap();
        let at = |x, y| a.frames()[0].get_pixel(x, y).0;
        assert_eq!(at(9, 60), [0, 80, 160]);
        assert_eq!(at(10, 60), [255; 3]);
        assert_eq!(at(120, H - 20), [0, 80, 160]);
        assert_eq!(at(W - 1, 0), [255; 3]);
        let small = Framing { zoom: 0.5, ..f };
        let b = s.animation(0..1, &small).unwrap();
        assert_eq!(b.frames()[0].get_pixel(W - 2, 2).0, [0, 80, 160]);
    }

    #[test]
    fn picture_adjustments_change_only_the_image() {
        let s = Source::from_bytes(&png(W, H, [200, 100, 50, 255])).unwrap();
        let pixel = |f: Framing| s.animation(0..1, &f).unwrap().frames()[0].get_pixel(120, 60).0;
        let gray = pixel(Framing {
            saturation: -100,
            ..Framing::default()
        });
        assert!(gray[0] == gray[1] && gray[1] == gray[2], "{gray:?}");
        let flat = pixel(Framing {
            contrast: -100,
            ..Framing::default()
        });
        assert_eq!(flat, [128; 3]);
        let bright = pixel(Framing {
            brightness: 50,
            ..Framing::default()
        });
        assert_eq!(bright, [255, 164, 114]);
    }

    #[test]
    fn range_cuts_the_gif() {
        let s = Source::from_bytes(&gif(10, 50)).unwrap();
        let a = s.animation(3..7, &Framing::default()).unwrap();
        assert_eq!(a.len(), 4);
        assert_eq!(a.frames()[0].get_pixel(0, 0)[0], 30);
        assert_eq!(a.duration_ms(), 200);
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
        assert_eq!("cover".parse::<Fit>().unwrap(), Fit::Cover);
        assert_eq!("contain".parse::<Fit>().unwrap(), Fit::Contain);
        assert_eq!("stretch".parse::<Fit>().unwrap(), Fit::Stretch);
        assert!("x".parse::<Fit>().is_err());
    }
}
