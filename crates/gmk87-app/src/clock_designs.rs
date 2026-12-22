//! Clocks drawn from scratch for the keyboard's own clock: it keeps running without the app and
//! shows battery, date and connection by itself. The firmware fixes the size of each picture and
//! the gaps between the hour digits; where they go and what they look like is up to the design.

use gmk87_proto::system_image::{SystemImage, SYSTEM_LEN};
use serde::{Deserialize, Serialize};

use crate::canvas::{letters, rounded, Align, Canvas, Font, Ink, Path, Point, Rgb};
use crate::clock_face::map;
use crate::i18n::t;

const W: usize = 240;
const H: usize = 135;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Design {
    #[default]
    Livery,
    Midnight,
    Sunset,
    Neon,
    Flip,
    Led,
    Aurora,
    Studio,
}

/// What the clock shows besides the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parts {
    pub battery: bool,
    pub date: bool,
    pub link: bool,
    /// Caps Lock and Windows-key lock marks, only while they are on.
    pub locks: bool,
    pub am_pm: bool,
    /// Live clocks only.
    pub system: bool,
    pub seconds: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self {
            battery: true,
            date: true,
            link: true,
            locks: true,
            am_pm: false,
            system: true,
            seconds: true,
        }
    }
}

/// Top left corner of each picture.
struct Layout {
    hour: [u16; 2],
    am_pm: [u16; 2],
    day: [u16; 2],
    month: [u16; 2],
    link: [u16; 2],
    caps: [u16; 2],
    win: [u16; 2],
    battery: [u16; 2],
}

const CENTERED: Layout = Layout {
    hour: [48, 40],
    am_pm: [196, 56],
    day: [86, 104],
    month: [122, 100],
    link: [6, 2],
    caps: [98, 2],
    win: [124, 2],
    battery: [186, 2],
};

/// Date on the right of the time.
const SIDE: Layout = Layout {
    hour: [12, 34],
    am_pm: [170, 66],
    day: [170, 38],
    month: [204, 34],
    ..CENTERED
};

struct Colors {
    text: Rgb,
    soft: Rgb,
    accent: Rgb,
}

impl Design {
    pub const ALL: [Self; 8] = [
        Self::Livery,
        Self::Midnight,
        Self::Sunset,
        Self::Neon,
        Self::Flip,
        Self::Led,
        Self::Aurora,
        Self::Studio,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Livery => t("Livery"),
            Self::Midnight => t("Midnight"),
            Self::Sunset => t("Sunset"),
            Self::Neon => t("Neon"),
            Self::Flip => t("Flip"),
            Self::Led => t("LED panel"),
            Self::Aurora => t("Aurora"),
            Self::Studio => t("Studio"),
        }
    }

    fn layout(self) -> Layout {
        match self {
            Self::Livery => Layout {
                hour: [10, 42],
                am_pm: [96, 104],
                day: [12, 104],
                month: [46, 100],
                battery: [186, 102],
                ..CENTERED
            },
            Self::Sunset | Self::Neon => SIDE,
            Self::Studio => Layout {
                hour: [12, 68],
                am_pm: [172, 100],
                day: [172, 72],
                month: [206, 68],
                ..CENTERED
            },
            _ => CENTERED,
        }
    }

    fn colors(self) -> Colors {
        let (text, soft, accent) = match self {
            Self::Livery => ([20, 20, 22], [110, 104, 94], [224, 58, 62]),
            Self::Midnight => ([255, 255, 255], [140, 146, 158], [94, 170, 255]),
            Self::Sunset => ([255, 255, 255], [255, 214, 190], [255, 196, 92]),
            Self::Neon => ([255, 255, 255], [120, 236, 255], [255, 64, 190]),
            Self::Flip => ([244, 244, 240], [150, 152, 158], [255, 178, 46]),
            Self::Led => ([255, 176, 32], [190, 122, 16], [255, 176, 32]),
            Self::Aurora => ([255, 255, 255], [178, 232, 226], [104, 246, 190]),
            Self::Studio => ([24, 24, 26], [120, 118, 112], [255, 92, 24]),
        };
        Colors { text, soft, accent }
    }

    /// Behind the hour and day digits it may only change from top to bottom: the same picture of a
    /// digit is used in every place.
    fn background(self) -> Canvas {
        let mut c = Canvas::new(W, H, [0; 3]);
        match self {
            Self::Livery => {
                c.sky(&[(0.0, [244, 238, 224])]);
                for (i, s) in crate::theme::STRIPES.iter().enumerate() {
                    let y = 52.0 + 6.0 * i as f32;
                    c.fill(&bent(y, 168.0, 52.0), [s.r(), s.g(), s.b()]);
                }
            }
            Self::Midnight => {
                c.rect([108.0, 98.0, 24.0, 2.0], 1.0, [94, 170, 255]);
            }
            Self::Sunset => {
                c.sky(&[
                    (0.0, [32, 22, 74]),
                    (45.0, [120, 38, 110]),
                    (85.0, [232, 88, 84]),
                    (112.0, [255, 176, 92]),
                ]);
                let sun = Ink::Fade([255, 244, 190], 84.0, [255, 150, 70], 126.0);
                c.circle([200.0, 112.0], 21.0, sun);
                hills(&mut c, 104.0, 9.0, 0.035, 1.2, [116, 34, 82]);
                hills(&mut c, 114.0, 8.0, 0.05, 3.9, [66, 20, 66]);
                hills(&mut c, 124.0, 5.0, 0.07, 0.4, [30, 12, 44]);
            }
            Self::Neon => {
                c.sky(&[(0.0, [12, 4, 32]), (70.0, [40, 8, 70]), (100.0, [92, 14, 104])]);
                c.rect([0.0, 101.0, 240.0, 34.0], 0.0, [14, 2, 34]);
                let grid = Ink::Alpha([255, 64, 190], 0.8);
                for i in -9..=9 {
                    let x = 120.0 + 12.0 * i as f32;
                    c.line(&[[x, 101.0], [120.0 + 48.0 * i as f32, 137.0]], 0.8, grid);
                }
                for y in [105.0, 110.5, 118.5, 130.0] {
                    c.line(&[[0.0, y], [240.0, y]], 0.8, grid);
                }
                c.rect([0.0, 100.0, 240.0, 1.6], 0.0, [120, 236, 255]);
            }
            Self::Flip => {
                c.sky(&[(0.0, [30, 31, 35]), (135.0, [18, 18, 21])]);
            }
            Self::Led => {
                c.sky(&[(0.0, [10, 8, 5])]);
                c.rect([0.0, 36.0, 240.0, 64.0], 0.0, [20, 15, 8]);
                for (col, row) in (0..60).flat_map(|x| (0..14).map(move |y| (x, y))) {
                    let at = [col as f32 * 4.0 + 2.0, row as f32 * 4.0 + 42.0];
                    c.circle(at, 1.5, [44, 32, 14]);
                }
            }
            Self::Aurora => {
                c.sky(&[
                    (0.0, [6, 18, 48]),
                    (40.0, [10, 58, 84]),
                    (96.0, [22, 116, 116]),
                    (135.0, [30, 60, 112]),
                ]);
                for (base, tint) in [
                    (100.0, [104, 246, 190]),
                    (109.0, [88, 190, 246]),
                    (118.0, [150, 110, 246]),
                ] {
                    let ink = Ink::Alpha(tint, 0.28);
                    hills(&mut c, base + 6.0, 5.0, 0.028, base, ink);
                }
                // The date needs an even background.
                c.rect([74.0, 101.0, 92.0, 30.0], 15.0, [14, 44, 84]);
                for k in 0..26 {
                    let (x, y) = ((k * 53 % 240) as f32, (k * 29 % 36) as f32);
                    c.circle([x, y], 0.6, Ink::Alpha([255; 3], 0.55));
                }
            }
            Self::Studio => {
                c.sky(&[(0.0, [236, 234, 228])]);
                c.rect([12.0, 46.0, 216.0, 2.0], 0.0, [24, 24, 26]);
                c.circle([220.0, 58.0], 5.0, [255, 92, 24]);
            }
        }
        c
    }

    fn big_digit(self, c: &mut Canvas, x: f32, y: f32, n: usize) {
        let colors = self.colors();
        let at = [x + 16.0, y + 28.0];
        match self {
            Self::Livery => {
                let path = numeral(at, Font::Narrow, 68.0, 26.0, n);
                c.stroke(&path, 4.0, [244, 238, 224]);
                c.fill(&path, colors.text);
            }
            Self::Midnight => c.fill(&numeral(at, Font::Thin, 66.0, 29.0, n), colors.text),
            Self::Sunset => {
                let path = numeral(at, Font::SemiBold, 58.0, 29.0, n);
                c.fill(&moved(&path, 1.0, 2.0), Ink::Alpha([60, 10, 60], 0.45));
                c.fill(&path, colors.text);
            }
            Self::Neon => {
                let path = numeral(at, Font::Narrow, 64.0, 25.0, n);
                for (width, alpha) in [(8.0, 0.16), (5.5, 0.3), (3.6, 1.0)] {
                    c.stroke(&path, width, Ink::Alpha(colors.accent, alpha));
                }
                c.stroke(&path, 1.8, [255, 206, 240]);
                // Last, to hide the lines where parts of a digit overlap.
                c.fill(&path, [54, 6, 72]);
            }
            Self::Flip => {
                card(c, [x + 1.0, y + 1.0, 30.0, 54.0], 5.0);
                c.fill(&numeral(at, Font::Narrow, 60.0, 25.0, n), colors.text);
                hinge(c, x + 1.0, y + 28.0, 30.0);
            }
            Self::Led => {
                let mut mask = Canvas::new(32, 56, [0; 3]);
                let path = numeral([15.0, 28.0], Font::Narrow, 72.0, 29.0, n);
                mask.fill(&path, [255; 3]);
                leds(c, x, y, &mask, 8, colors.text);
            }
            Self::Aurora => c.fill(&numeral(at, Font::Medium, 60.0, 29.0, n), colors.text),
            Self::Studio => c.fill(&numeral(at, Font::Narrow, 74.0, 28.0, n), colors.text),
        }
    }

    fn colon(self, c: &mut Canvas, x: f32, y: f32) {
        let colors = self.colors();
        let dots = |gap: f32| [[x + 8.0, y + 28.0 - gap], [x + 8.0, y + 28.0 + gap]];
        let mut pair = |gap: f32, r: f32, ink: Rgb| {
            for at in dots(gap) {
                c.circle(at, r, ink);
            }
        };
        match self {
            Self::Livery => {
                for at in dots(9.0) {
                    c.circle(at, 5.6, [244, 238, 224]);
                    c.circle(at, 3.8, colors.text);
                }
            }
            Self::Midnight => pair(9.0, 2.0, colors.accent),
            Self::Neon => {
                for at in dots(9.0) {
                    c.circle(at, 5.0, Ink::Alpha(colors.soft, 0.25));
                    c.circle(at, 2.8, colors.soft);
                }
            }
            Self::Led => {
                let mut mask = Canvas::new(16, 56, [0; 3]);
                mask.rect([4.0, 16.0, 8.0, 8.0], 0.0, [255; 3]);
                mask.rect([4.0, 32.0, 8.0, 8.0], 0.0, [255; 3]);
                leds(c, x, y, &mask, 4, colors.text);
            }
            Self::Studio => pair(10.0, 4.0, colors.accent),
            Self::Flip => pair(8.0, 3.0, colors.accent),
            _ => pair(9.0, 3.4, colors.text),
        }
    }

    fn small_digit(self, c: &mut Canvas, x: f32, y: f32, n: usize) {
        let colors = self.colors();
        let at = [x + 8.0, y + 12.0];
        match self {
            Self::Flip => {
                card(c, [x + 0.5, y + 1.0, 15.0, 22.0], 3.0);
                c.fill(&numeral(at, Font::Narrow, 22.0, 11.0, n), colors.text);
                hinge(c, x + 0.5, y + 12.0, 15.0);
            }
            Self::Midnight => c.fill(&numeral(at, Font::Medium, 22.0, 15.0, n), colors.text),
            _ => c.fill(&numeral(at, Font::SemiBold, 26.0, 15.5, n), colors.text),
        }
    }

    fn month(self, c: &mut Canvas, x: f32, y: f32, name: &str) {
        let colors = self.colors();
        let (font, size, ink) = match self {
            Self::Midnight => (Font::Medium, 14.0, colors.soft),
            Self::Aurora | Self::Sunset => (Font::SemiBold, 14.0, colors.soft),
            Self::Livery | Self::Studio => (Font::Narrow, 22.0, colors.accent),
            _ => (Font::Narrow, 20.0, colors.soft),
        };
        let at = [x + 1.0, y + 16.0];
        c.fill(&fitted(at, font, size, 30.0, name), ink);
    }

    fn mark(self, c: &mut Canvas, x: f32, y: f32, text: &str) {
        let ink = self.colors().accent;
        c.fill(&fitted([x + 1.0, y + 12.0], Font::Narrow, 17.0, 22.0, text), ink);
    }

    fn lock(self, c: &mut Canvas, x: f32, y: f32, letter: &str) {
        let Colors { text, soft, .. } = self.colors();
        c.stroke(&rounded([x + 4.0, y + 8.0, 16.0, 16.0], 4.0), 1.4, soft);
        c.text([x + 12.0, y + 16.0], Align::Center, Font::Narrow, 14.0, letter, text);
    }

    pub fn build(self, parts: &Parts) -> SystemImage {
        let l = self.layout();
        let back = self.background();
        let mut art = Art {
            bytes: vec![0; SYSTEM_LEN],
            back: &back,
        };
        art.picture(map::BACKGROUND, [0, 0], (240, 135), |_, _, _| {});
        for n in 0..10 {
            art.picture(map::BIG + n * map::BIG_STEP, l.hour, (32, 56), |c, x, y| {
                self.big_digit(c, x, y, n)
            });
            art.picture(map::SMALL + n * map::SMALL_STEP, l.day, (16, 24), |c, x, y| {
                if parts.date {
                    self.small_digit(c, x, y, n)
                }
            });
        }
        art.picture(map::COLON, [l.hour[0] + 64, l.hour[1]], (16, 56), |c, x, y| {
            self.colon(c, x, y)
        });
        for (offset, text) in [(map::AM, "AM"), (map::PM, "PM")] {
            art.picture(offset, l.am_pm, (24, 24), |c, x, y| {
                if parts.am_pm {
                    self.mark(c, x, y, text)
                }
            });
        }
        for (i, name) in crate::changelog::MONTHS.into_iter().enumerate() {
            art.picture(map::MONTH + i * map::MONTH_STEP, l.month, (32, 32), |c, x, y| {
                if parts.date {
                    self.month(c, x, y, &short(name))
                }
            });
        }
        let colors = self.colors();
        // Red and orange already mean a low battery.
        let good = match self {
            Self::Livery | Self::Flip | Self::Studio => [98, 187, 71],
            _ => colors.accent,
        };
        for (i, offset) in map::CONNECTION.into_iter().enumerate() {
            art.picture(offset, l.link, (88, 32), |c, x, y| {
                if parts.link {
                    link(c, [x + 4.0, y + 16.0], i, colors.text)
                }
            });
        }
        for (i, offset) in map::BATTERY.into_iter().enumerate() {
            art.picture(offset, l.battery, (48, 32), |c, x, y| {
                if parts.battery {
                    let level = [1.0, 0.07, 0.12, 0.25, 0.5, 0.74, 1.0][i];
                    let at = [x + 45.0, y + 16.0];
                    battery(c, at, level, i == 0, colors.text, good)
                }
            });
        }
        for (on, off, at, letter, h) in [
            (map::CAPS_ON, map::CAPS_OFF, l.caps, "A", 32),
            (map::WIN_ON, map::WIN_OFF, l.win, "W", 31),
        ] {
            art.picture(on, at, (24, h), |c, x, y| {
                if parts.locks {
                    self.lock(c, x, y, letter)
                }
            });
            art.picture(off, at, (24, h), |_, _, _| {});
        }
        SystemImage::parse(art.bytes).expect("the headers written above")
    }
}

struct Art<'a> {
    bytes: Vec<u8>,
    back: &'a Canvas,
}

impl Art<'_> {
    /// Header and pixels of one picture, painted over what is behind it.
    fn picture(
        &mut self,
        offset: usize,
        [x, y]: [u16; 2],
        (w, h): (u16, u16),
        paint: impl FnOnce(&mut Canvas, f32, f32),
    ) {
        let mut c = self.back.clone();
        paint(&mut c, f32::from(x), f32::from(y));
        let mut out = Vec::with_capacity(8 + usize::from(w) * usize::from(h) * 2);
        for v in [x, y, x + w, y + h] {
            out.extend(v.to_be_bytes());
        }
        for py in y..y + h {
            for px in x..x + w {
                let color = c.pixel(px.into(), py.into());
                out.extend(gmk87_proto::system_image::rgb565(color).to_be_bytes());
            }
        }
        self.bytes[offset..offset + out.len()].copy_from_slice(&out);
    }
}

/// First three letters of a name in the interface language (English when the font lacks it).
pub fn short(name: &'static str) -> String {
    let cut = |s: &str| s.chars().take(3).collect::<String>().to_uppercase();
    let text = cut(t(name));
    if text.chars().all(|c| u32::from(c) < 0x250 && c.is_alphabetic()) {
        text
    } else {
        cut(name)
    }
}

/// A digit centered at `at`, squeezed so that a zero is at most `width` wide.
fn numeral(at: Point, font: Font, size: f32, width: f32, n: usize) -> Path {
    let (_, zero) = letters([0.0; 2], Align::Left, font, size, "0");
    let squeeze = (width / zero).min(1.0);
    let (path, _) = letters([0.0; 2], Align::Center, font, size, &n.to_string());
    scaled(path, squeeze, at)
}

/// Text from the left, squeezed to `width`.
pub fn fitted(at: Point, font: Font, size: f32, width: f32, text: &str) -> Path {
    let (path, own) = letters([0.0; 2], Align::Left, font, size, text);
    scaled(path, (width / own.max(1.0)).min(1.0), at)
}

fn scaled(mut path: Path, squeeze: f32, at: Point) -> Path {
    for p in path.iter_mut().flatten() {
        *p = [at[0] + p[0] * squeeze, at[1] + p[1]];
    }
    path
}

fn moved(path: &Path, dx: f32, dy: f32) -> Path {
    path.iter()
        .map(|l| l.iter().map(|p| [p[0] + dx, p[1] + dy]).collect())
        .collect()
}

/// A stripe 6 high that runs from the left and turns up at `turn`; `first` is the top stripe's.
fn bent(y: f32, turn: f32, first: f32) -> Path {
    const SLOPE: f32 = 1.43;
    const MITER: f32 = 0.52;
    let corner = |y: f32| turn + (y - first) * MITER;
    let up = |y: f32| corner(y) + (y + 4.0) / SLOPE;
    let (a, b) = (y, y + 6.05);
    vec![vec![
        [-1.0, a],
        [corner(a), a],
        [up(a), -4.0],
        [up(b), -4.0],
        [corner(b), b],
        [-1.0, b],
    ]]
}

fn hills(c: &mut Canvas, base: f32, tall: f32, wave: f32, phase: f32, ink: impl Into<Ink>) {
    let mut line: Vec<Point> = (0..=60)
        .map(|i| {
            let x = i as f32 * 4.0;
            let k = x * wave + phase;
            [x, base - tall * (k.sin() * 0.65 + (k * 2.3).sin() * 0.35)]
        })
        .collect();
    line.extend([[240.0, 136.0], [0.0, 136.0]]);
    c.fill(&vec![line], ink);
}

fn card(c: &mut Canvas, [x, y, w, h]: [f32; 4], round: f32) {
    c.rect([x, y + 1.0, w, h], round, Ink::Alpha([0; 3], 0.5));
    c.rect([x, y, w, h], round, Ink::Fade([72, 74, 82], y, [44, 45, 51], y + h));
    c.rect([x, y + h / 2.0, w, h / 2.0], round, Ink::Alpha([0; 3], 0.22));
}

fn hinge(c: &mut Canvas, x: f32, y: f32, w: f32) {
    c.rect([x, y - 0.75, w, 1.5], 0.0, [20, 20, 24]);
}

/// Lights the 4×4 cells of the panel that `mask` covers at least by half.
fn leds(c: &mut Canvas, x: f32, y: f32, mask: &Canvas, columns: usize, on: Rgb) {
    for (col, row) in (0..columns).flat_map(|x| (0..14).map(move |y| (x, y))) {
        let sum: u32 = (0..16)
            .map(|k| u32::from(mask.pixel(col * 4 + k % 4, row * 4 + k / 4)[0]))
            .sum();
        if sum / 16 >= 118 {
            let at = [x + col as f32 * 4.0 + 2.0, y + row as f32 * 4.0 + 2.0];
            c.circle(at, 2.3, Ink::Alpha(on, 0.3));
            c.circle(at, 1.7, on);
        }
    }
}

/// `at`: the right end. `level` from 0 to 1.
pub fn battery(c: &mut Canvas, at: Point, level: f32, charging: bool, text: Rgb, good: Rgb) {
    let (w, h) = (28.0, 13.0);
    let (x, y) = (at[0] - w - 3.0, at[1] - h / 2.0);
    c.stroke(&rounded([x, y, w, h], 4.0), 1.4, text);
    c.rect([x + w + 1.4, y + 4.0, 2.0, 5.0], 1.0, text);
    let ink = match level {
        l if l <= 0.12 && !charging => [240, 70, 62],
        l if l <= 0.25 && !charging => [250, 160, 40],
        _ => good,
    };
    let room = w - 5.0;
    c.rect([x + 2.5, y + 2.5, (room * level).max(2.5), h - 5.0], 2.0, ink);
    if charging {
        let bolt = |k: f32| {
            let m = [x + w / 2.0, at[1]];
            [[2.5, -7.5], [-4.5, 1.2], [-0.4, 1.2], [-2.5, 7.5], [4.5, -1.2], [0.4, -1.2]]
                .map(|p| [m[0] + p[0] * k, m[1] + p[1] * k])
                .to_vec()
        };
        let dark = u32::from(text[0]) + u32::from(text[1]) + u32::from(text[2]) < 380;
        c.stroke(&vec![bolt(1.0)], 2.0, if dark { [255; 3] } else { [0; 3] });
        c.fill(&vec![bolt(1.0)], text);
    }
}

/// `kind` in the firmware's order: 2.4 GHz, Bluetooth 1 to 3, cable, none.
pub fn link(c: &mut Canvas, [x, y]: Point, kind: usize, ink: Rgb) {
    let label = match kind {
        0 => {
            c.circle([x + 8.0, y + 5.0], 1.7, ink);
            for r in [5.0, 9.0] {
                c.arc([x + 8.0, y + 5.0], r, (-0.125, 0.125), 1.8, ink);
            }
            "2.4G"
        }
        1..=3 => {
            let rune = [[-4.0, -3.5], [4.0, 3.5], [0.0, 7.5], [0.0, -7.5], [4.0, -3.5], [-4.0, 3.5]];
            c.line(&rune.map(|p| [x + 7.0 + p[0], y + p[1]]), 1.6, ink);
            ["BT 1", "BT 2", "BT 3"][kind - 1]
        }
        4 => {
            c.line(&[[x + 1.0, y], [x + 14.0, y]], 1.6, ink);
            c.circle([x + 1.8, y], 2.2, ink);
            c.fill(&vec![vec![[x + 13.0, y - 3.0], [x + 17.5, y], [x + 13.0, y + 3.0]]], ink);
            c.line(&[[x + 4.5, y], [x + 7.0, y - 4.0], [x + 10.0, y - 4.0]], 1.3, ink);
            c.line(&[[x + 6.5, y], [x + 9.0, y + 4.0], [x + 11.0, y + 4.0]], 1.3, ink);
            "USB"
        }
        _ => return,
    };
    c.text([x + 22.0, y], Align::Left, Font::Narrow, 15.0, label, ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock_face::{DAY_SLOTS, HOUR_SLOTS};
    use gmk87_proto::system_image::Drawing;

    fn everything() -> Parts {
        Parts {
            am_pm: true,
            ..Parts::default()
        }
    }

    /// The real copy lives outside git: checked where it exists.
    #[test]
    fn pictures_have_the_places_and_sizes_the_firmware_reads() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../backup");
        let real = std::fs::read(root.join("desenhos-originais/sistema_000000.bin"));
        let built = Design::Livery.build(&everything());
        assert_eq!(built.drawings().len(), 53);
        let Ok(real) = real else { return };
        let real = SystemImage::parse(real).unwrap();
        let shape = |d: &Drawing| (d.offset, d.width, d.height);
        let sizes = |i: &SystemImage| i.drawings().iter().map(shape).collect::<Vec<_>>();
        assert_eq!(sizes(&built), sizes(&real));
    }

    /// Everywhere each group of pictures lands on the screen.
    fn places(img: &SystemImage) -> Vec<(&'static str, [i32; 4])> {
        let at = |offset: usize, dx: i32| {
            let d = img.at(offset).unwrap();
            let (x, y) = (i32::from(d.x) + dx, i32::from(d.y));
            [x, y, x + i32::from(d.width), y + i32::from(d.height)]
        };
        let mut out = vec![
            ("colon", at(map::COLON, 0)),
            ("am/pm", at(map::AM, 0)),
            ("month", at(map::MONTH, 0)),
            ("link", at(map::CONNECTION[0], 0)),
            ("battery", at(map::BATTERY[0], 0)),
            ("caps", at(map::CAPS_ON, 0)),
            ("win", at(map::WIN_ON, 0)),
        ];
        out.extend(HOUR_SLOTS.map(|dx| ("hour", at(map::BIG, dx))));
        out.extend(DAY_SLOTS.map(|dx| ("day", at(map::SMALL, dx))));
        out
    }

    #[test]
    fn nothing_overlaps_or_leaves_the_screen() {
        for design in Design::ALL {
            let places = places(&design.build(&everything()));
            for (i, (name, a)) in places.iter().enumerate() {
                assert!(a[0] >= 0 && a[1] >= 0 && a[2] <= 240 && a[3] <= 135, "{design:?} {name}");
                for (other, b) in &places[i + 1..] {
                    let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
                    assert!(apart, "{design:?}: {name} over {other}");
                }
            }
        }
    }

    #[test]
    fn behind_repeated_digits_the_background_repeats_too() {
        for design in Design::ALL {
            let (back, l) = (design.background(), design.layout());
            for (at, (w, h), slots) in [
                (l.hour, (32, 56), &HOUR_SLOTS[..]),
                (l.day, (16, 24), &DAY_SLOTS[..]),
            ] {
                for &dx in slots {
                    for (x, y) in (0..w).flat_map(|x| (0..h).map(move |y| (x, y))) {
                        let (px, py) = (usize::from(at[0]) + x, usize::from(at[1]) + y);
                        let same = back.pixel(px, py) == back.pixel(px + dx as usize, py);
                        assert!(same, "{design:?} at {px},{py} + {dx}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_part_turned_off_leaves_only_the_background() {
        let none = Parts {
            battery: false,
            date: false,
            link: false,
            locks: false,
            ..Parts::default()
        };
        let img = Design::Sunset.build(&none);
        let back = img.at(map::BACKGROUND).unwrap();
        for offset in [map::BATTERY[0], map::MONTH, map::CONNECTION[4], map::CAPS_ON, map::PM] {
            let d = img.at(offset).unwrap();
            for (x, y) in (0..d.width).flat_map(|x| (0..d.height).map(move |y| (x, y))) {
                assert_eq!(img.pixel(&d, x, y), img.pixel(&back, d.x + x, d.y + y));
            }
        }
    }
}
