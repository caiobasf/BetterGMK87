//! The keyboard's own clock, customized: starts from the copy of the stock graphics
//! (`backup/original-artwork/system_000000.bin`), swaps the palette of every graphic and, if
//! the user wants, redraws the digits. Sizes stay the same as the originals, so the firmware
//! keeps composing the screen the same way.
//!
//! The result is a new copy of pages 0–3. Writing it to the keyboard depends on the project
//! firmware (the stock `0x24` command is forbidden in the app).

use std::path::PathBuf;

use chrono::{Datelike, NaiveDateTime, Timelike};
use gmk87_proto::system_image::{Drawing, Rgb, SystemImage};
use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::font;
use crate::i18n::t;

/// Colors of the stock graphics.
const ORIGINAL: Palette = Palette {
    background: [0, 117, 148],
    foreground: [197, 255, 246],
    accent: [131, 250, 180],
    detail: [205, 206, 164],
};

/// Where the clock graphics sit in the copy (header offset). Checked against the copy taken
/// from the real keyboard (`docs/HARDWARE_RESEARCH.md`).
mod map {
    pub const BACKGROUND: usize = 0x00000;
    /// Connection icons (2.4G, BT1–3, cable, empty), 88×32 in the corner.
    pub const CONNECTION: [usize; 6] = [0x0FD28, 0x11330, 0x12938, 0x13F40, 0x15548, 0x16B50];
    /// Battery, from the bolt (charging) to full.
    pub const BATTERY: [usize; 7] = [
        0x19978, 0x1A580, 0x1B188, 0x1BD90, 0x1C998, 0x1D5A0, 0x1E1A8,
    ];
    /// Large hour digits, 0–9 (32×56).
    pub const BIG: usize = 0x1EDB0;
    pub const BIG_STEP: usize = 0xE08;
    pub const COLON: usize = 0x27A00;
    pub const AM: usize = 0x28108;
    pub const PM: usize = 0x28590;
    /// Months, January to December (32×32).
    pub const MONTH: usize = 0x28A18;
    pub const MONTH_STEP: usize = 0x808;
    /// Small day digits, 0–9 (16×24).
    pub const SMALL: usize = 0x2EA78;
    pub const SMALL_STEP: usize = 0x308;
}

/// Where the firmware places each digit, added to the graphic's x (estimated from the colon's
/// position; verify on the keyboard).
const HOUR_SLOTS: [i32; 4] = [0, 32, 80, 112];
const DAY_SLOTS: [i32; 2] = [0, 16];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub background: Rgb,
    pub foreground: Rgb,
    /// AM/PM and battery.
    pub accent: Rgb,
    /// Background decorations.
    pub detail: Rgb,
}

pub const PALETTES: [(&str, Palette); 8] = [
    ("Original", ORIGINAL),
    (
        "Graphite",
        Palette {
            background: [22, 22, 24],
            foreground: [240, 240, 240],
            accent: [255, 122, 26],
            detail: [96, 96, 102],
        },
    ),
    (
        "Amber",
        Palette {
            background: [12, 7, 0],
            foreground: [255, 176, 0],
            accent: [255, 96, 0],
            detail: [120, 72, 0],
        },
    ),
    (
        "Terminal",
        Palette {
            background: [0, 14, 6],
            foreground: [70, 255, 120],
            accent: [200, 255, 90],
            detail: [0, 110, 45],
        },
    ),
    (
        "Midnight",
        Palette {
            background: [12, 16, 50],
            foreground: [175, 205, 255],
            accent: [255, 120, 200],
            detail: [70, 82, 145],
        },
    ),
    (
        "Wine",
        Palette {
            background: [62, 10, 34],
            foreground: [255, 196, 226],
            accent: [255, 140, 90],
            detail: [150, 62, 100],
        },
    ),
    (
        "Paper",
        Palette {
            background: [236, 230, 214],
            foreground: [36, 36, 42],
            accent: [205, 60, 40],
            detail: [168, 158, 136],
        },
    ),
    (
        "Orange",
        Palette {
            background: [255, 110, 20],
            foreground: [255, 255, 255],
            accent: [40, 20, 10],
            detail: [255, 180, 120],
        },
    ),
];

/// Digit drawing style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DigitStyle {
    #[default]
    Original,
    /// Only the outline of the originals.
    Outline,
    /// The originals with a shadow in the accent color.
    Shadow,
    /// Seven segments, like a digital clock.
    Segments,
    /// Large pixels, the status screen's font.
    Pixel,
}

impl DigitStyle {
    pub const ALL: [Self; 5] = [
        Self::Original,
        Self::Outline,
        Self::Shadow,
        Self::Segments,
        Self::Pixel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => t("Original"),
            Self::Outline => t("Outline"),
            Self::Shadow => t("Shadow"),
            Self::Segments => t("Segments"),
            Self::Pixel => t("Pixel"),
        }
    }
}

/// What the user picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockFace {
    pub palette: Palette,
    pub digits: DigitStyle,
    /// Keeps the line, the square and the small dashes of the background.
    pub decor: bool,
}

impl Default for ClockFace {
    fn default() -> Self {
        Self {
            palette: ORIGINAL,
            digits: DigitStyle::Original,
            decor: true,
        }
    }
}

/// Where the app keeps the copy of the stock graphics.
pub fn original_path() -> PathBuf {
    crate::claude::app_dir()
        .join("clock")
        .join("system_original.bin")
}

/// Where earlier versions kept it (`relogio\sistema_original.bin`); still read if present.
fn legacy_original_path() -> PathBuf {
    crate::claude::app_dir()
        .join("relogio")
        .join("sistema_original.bin")
}

pub fn load_original() -> Option<SystemImage> {
    let bytes = std::fs::read(original_path())
        .or_else(|_| std::fs::read(legacy_original_path()))
        .ok()?;
    SystemImage::parse(bytes).ok()
}

/// Reads a copy picked by the user and stores it for next time.
pub fn import_original(from: &std::path::Path) -> Result<SystemImage, String> {
    let bytes = std::fs::read(from).map_err(|e| e.to_string())?;
    let img = SystemImage::parse(bytes.clone()).map_err(|e| e.to_string())?;
    if img.at(map::BIG).is_none() || img.at(map::MONTH).is_none() {
        return Err(t("doesn't look like a copy of the GMK87 drawings (the digits are missing)").into());
    }
    let to = original_path();
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
    Ok(img)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8
    })
}

/// Position of `c` along the line `a`→`b` (0 to 1) and its distance from that line.
fn along(c: Rgb, a: Rgb, b: Rgb) -> (f32, f32) {
    let v: [f32; 3] = std::array::from_fn(|i| f32::from(b[i]) - f32::from(a[i]));
    let w: [f32; 3] = std::array::from_fn(|i| f32::from(c[i]) - f32::from(a[i]));
    let vv: f32 = v.iter().map(|x| x * x).sum();
    let t = (v.iter().zip(&w).map(|(x, y)| x * y).sum::<f32>() / vv).clamp(0.0, 1.0);
    let d: f32 = (0..3)
        .map(|i| (w[i] - v[i] * t).powi(2))
        .sum::<f32>()
        .sqrt();
    (t, d)
}

/// New color of a pixel: each original color (and the edge blends) maps to the new palette's.
fn recolor(c: Rgb, to: &Palette) -> Rgb {
    let from = ORIGINAL;
    let lines = [
        (from.foreground, to.foreground),
        (from.accent, to.accent),
        (from.detail, to.detail),
    ];
    let best = lines
        .iter()
        .map(|&(o, n)| {
            let (t, d) = along(c, from.background, o);
            (d, t, n)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match best {
        Some((d, t, n)) if d < 48.0 => mix(to.background, n, t),
        // Colors outside the palette (the low battery, in red) are kept.
        _ => c,
    }
}

/// Mask (0 to 1) of the light part of an original graphic.
fn ink(img: &SystemImage, d: &Drawing) -> Vec<f32> {
    let mut out = Vec::with_capacity(usize::from(d.width) * usize::from(d.height));
    for y in 0..d.height {
        for x in 0..d.width {
            let (t, _) = along(img.pixel(d, x, y), ORIGINAL.background, ORIGINAL.foreground);
            out.push(t);
        }
    }
    out
}

/// Paints by the coverage of `inside`, with 4×4 samples per pixel.
fn coverage(w: u16, h: u16, inside: impl Fn(f32, f32) -> bool) -> Vec<f32> {
    const SS: u16 = 4;
    let mut out = Vec::with_capacity(usize::from(w) * usize::from(h));
    for y in 0..h {
        for x in 0..w {
            let mut n = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = f32::from(x) + (f32::from(sx) + 0.5) / f32::from(SS);
                    let fy = f32::from(y) + (f32::from(sy) + 0.5) / f32::from(SS);
                    n += u16::from(inside(fx, fy));
                }
            }
            out.push(f32::from(n) / f32::from(SS * SS));
        }
    }
    out
}

/// Lit segments of each digit: a, b, c, d, e, f, g.
const SEGMENTS: [u8; 10] = [
    0b1111110, 0b0110000, 0b1101101, 0b1111001, 0b0110011, 0b1011011, 0b1011111, 0b1110000,
    0b1111111, 0b1111011,
];

fn segments(digit: usize, w: u16, h: u16) -> Vec<f32> {
    let (w, h) = (f32::from(w), f32::from(h));
    // On the small digits, thicker bars so they don't vanish.
    let t = if w < 24.0 { w * 0.24 } else { w * 0.19 };
    let m = w * 0.1;
    let (l, r) = (m, w - m);
    let (top, mid, bottom) = (h * 0.07, h / 2.0, h * 0.93);
    let gap = t * 0.25;
    let on = SEGMENTS[digit];
    // Each segment: a bar with beveled ends.
    let horizontal = |y: f32| {
        move |px: f32, py: f32| {
            let dy = (py - y).abs();
            dy <= t / 2.0 && px >= l + gap + dy && px <= r - gap - dy
        }
    };
    let vertical = |x: f32, y0: f32, y1: f32| {
        move |px: f32, py: f32| {
            let dx = (px - x).abs();
            dx <= t / 2.0 && py >= y0 + gap + dx && py <= y1 - gap - dx
        }
    };
    let (lx, rx) = (l + t / 2.0, r - t / 2.0);
    let (ty, by) = (top + t / 2.0, bottom - t / 2.0);
    coverage(w as u16, h as u16, |x, y| {
        let lit = |bit: u8| on & (1 << (6 - bit)) != 0;
        (lit(0) && horizontal(ty)(x, y))
            || (lit(1) && vertical(rx, ty, mid)(x, y))
            || (lit(2) && vertical(rx, mid, by)(x, y))
            || (lit(3) && horizontal(by)(x, y))
            || (lit(4) && vertical(lx, mid, by)(x, y))
            || (lit(5) && vertical(lx, ty, mid)(x, y))
            || (lit(6) && horizontal(mid)(x, y))
    })
}

fn pixel_digit(digit: usize, w: u16, h: u16) -> Vec<f32> {
    let rows = font::glyph_rows(char::from(b'0' + digit as u8));
    let scale_x = f32::from(w) / (font::GLYPH_W as f32 + 1.0);
    let scale_y = f32::from(h) / (font::GLYPH_H as f32 + 1.0);
    let s = scale_x.min(scale_y).floor().max(1.0);
    let ox = (f32::from(w) - s * font::GLYPH_W as f32) / 2.0;
    let oy = (f32::from(h) - s * font::GLYPH_H as f32) / 2.0;
    coverage(w, h, |x, y| {
        let (cx, cy) = (((x - ox) / s).floor(), ((y - oy) / s).floor());
        if cx < 0.0 || cy < 0.0 || cx >= font::GLYPH_W as f32 || cy >= font::GLYPH_H as f32 {
            return false;
        }
        rows[cy as usize] & (0x10 >> cx as u32) != 0
    })
}

fn outline(mask: &[f32], w: u16, h: u16) -> Vec<f32> {
    let (w, h) = (i32::from(w), i32::from(h));
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= h {
            0.0
        } else {
            mask[(y * w + x) as usize]
        }
    };
    let mut out = vec![0.0; mask.len()];
    for y in 0..h {
        for x in 0..w {
            let me = at(x, y);
            let around = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                .iter()
                .map(|(dx, dy)| at(x + dx, y + dy))
                .fold(1.0f32, f32::min);
            out[(y * w + x) as usize] = (me - around).max(0.0) * 1.2;
        }
    }
    out
}

/// Pixels of a digit (large or small) in the chosen style.
fn digit_pixels(
    img: &SystemImage,
    d: &Drawing,
    digit: usize,
    style: DigitStyle,
    p: &Palette,
) -> Vec<Rgb> {
    let original = ink(img, d);
    let (w, h) = (d.width, d.height);
    let (mask, shadow) = match style {
        DigitStyle::Original => (original, None),
        DigitStyle::Outline => (outline(&original, w, h), None),
        DigitStyle::Shadow => {
            let off = (w / 16).max(1);
            let mut s = vec![0.0; original.len()];
            for y in off..h {
                for x in off..w {
                    let i = usize::from(y) * usize::from(w) + usize::from(x);
                    let j = usize::from(y - off) * usize::from(w) + usize::from(x - off);
                    s[i] = original[j];
                }
            }
            (original, Some(s))
        }
        DigitStyle::Segments => (segments(digit, w, h), None),
        DigitStyle::Pixel => (pixel_digit(digit, w, h), None),
    };
    mask.iter()
        .enumerate()
        .map(|(i, &m)| {
            let base = match &shadow {
                Some(s) => mix(p.background, p.accent, s[i]),
                None => p.background,
            };
            mix(base, p.foreground, m)
        })
        .collect()
}

/// Builds the new copy of pages 0–3.
pub fn build(original: &SystemImage, face: &ClockFace) -> SystemImage {
    let mut img = original.clone();
    let p = face.palette;
    img.map_colors(|d, c| {
        if d.offset == map::BACKGROUND && !face.decor {
            return p.background;
        }
        recolor(c, &p)
    });
    if face.digits != DigitStyle::Original {
        for (base, step) in [(map::BIG, map::BIG_STEP), (map::SMALL, map::SMALL_STEP)] {
            for n in 0..10 {
                let offset = base + n * step;
                if let Some(d) = original.at(offset) {
                    let pixels = digit_pixels(original, &d, n, face.digits, &p);
                    let _ = img.replace(offset, &pixels);
                }
            }
        }
        if face.digits == DigitStyle::Segments || face.digits == DigitStyle::Pixel {
            if let Some(d) = original.at(map::COLON) {
                let (w, h) = (f32::from(d.width), f32::from(d.height));
                let r = w * 0.2;
                let square = face.digits == DigitStyle::Pixel;
                let mask = coverage(d.width, d.height, |x, y| {
                    [h * 0.32, h * 0.68].iter().any(|&cy| {
                        let (dx, dy) = (x - w / 2.0, y - cy);
                        if square {
                            dx.abs() <= r && dy.abs() <= r
                        } else {
                            (dx * dx + dy * dy).sqrt() <= r
                        }
                    })
                });
                let pixels: Vec<Rgb> = mask
                    .iter()
                    .map(|&m| mix(p.background, p.foreground, m))
                    .collect();
                let _ = img.replace(map::COLON, &pixels);
            }
        }
    }
    img
}

/// How the keyboard should show the time `now`, for the preview.
pub fn preview(img: &SystemImage, now: NaiveDateTime) -> RgbImage {
    let mut out = RgbImage::new(240, 135);
    let mut put = |offset: usize, dx: i32| {
        let Some(d) = img.at(offset) else { return };
        for y in 0..d.height {
            for x in 0..d.width {
                let px = i32::from(d.x) + dx + i32::from(x);
                let py = i32::from(d.y + y);
                if (0..240).contains(&px) && (0..135).contains(&py) {
                    out.put_pixel(px as u32, py as u32, image::Rgb(img.pixel(&d, x, y)));
                }
            }
        }
    };
    put(map::BACKGROUND, 0);
    put(map::CONNECTION[4], 0);
    put(map::BATTERY[6], 0);
    let hour = match now.hour() % 12 {
        0 => 12,
        h => h,
    } as usize;
    let digits = [
        hour / 10,
        hour % 10,
        now.minute() as usize / 10,
        now.minute() as usize % 10,
    ];
    for (slot, n) in HOUR_SLOTS.iter().zip(digits) {
        put(map::BIG + n * map::BIG_STEP, *slot);
    }
    put(map::COLON, 0);
    put(if now.hour() < 12 { map::AM } else { map::PM }, 0);
    let day = now.day() as usize;
    for (slot, n) in DAY_SLOTS.iter().zip([day / 10, day % 10]) {
        put(map::SMALL + n * map::SMALL_STEP, *slot);
    }
    put(map::MONTH + now.month0() as usize * map::MONTH_STEP, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_palette_keeps_the_original_colors() {
        for c in [
            ORIGINAL.background,
            ORIGINAL.foreground,
            ORIGINAL.accent,
            ORIGINAL.detail,
            [235, 104, 92],
        ] {
            let n = recolor(c, &ORIGINAL);
            assert!(
                n.iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 1),
                "{c:?} became {n:?}"
            );
        }
    }

    #[test]
    fn palette_maps_each_original_color() {
        let (_, p) = PALETTES[1];
        assert_eq!(recolor(ORIGINAL.background, &p), p.background);
        assert_eq!(recolor(ORIGINAL.foreground, &p), p.foreground);
        assert_eq!(recolor(ORIGINAL.accent, &p), p.accent);
        // Anti-aliased edge: halfway.
        let half = mix(ORIGINAL.background, ORIGINAL.foreground, 0.5);
        let n = recolor(half, &p);
        assert!(n[0] > 100 && n[0] < 160, "{n:?}");
    }

    #[test]
    fn segments_light_the_right_bars() {
        let one = segments(1, 32, 56);
        let eight = segments(8, 32, 56);
        let lit = |m: &[f32]| m.iter().filter(|&&v| v > 0.5).count();
        assert!(lit(&eight) > lit(&one) * 2);
        // The "1" does not light the left side.
        assert!(one[30 * 32 + 4] < 0.1);
    }
}
