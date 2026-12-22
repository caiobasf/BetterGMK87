//! Smooth shapes and vector text for the keyboard's 240×135 screen.

use std::sync::OnceLock;

use image::RgbImage;
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

pub type Rgb = [u8; 3];
pub type Point = [f32; 2];
/// Closed outlines, filled with the nonzero rule.
pub type Path = Vec<Vec<Point>>;

/// Sub-rows per pixel; across the row the coverage is exact.
const ROWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Medium,
    SemiBold,
    /// Windows' Bahnschrift, condensed and bold (Montserrat when it is missing).
    Narrow,
    /// Windows' Segoe UI Light (Montserrat when it is missing).
    Thin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// What a shape is painted with.
#[derive(Debug, Clone, Copy)]
pub enum Ink {
    Solid(Rgb),
    Alpha(Rgb, f32),
    /// From one color at the first height to another at the second.
    Fade(Rgb, f32, Rgb, f32),
}

impl From<Rgb> for Ink {
    fn from(c: Rgb) -> Self {
        Self::Solid(c)
    }
}

impl Ink {
    fn at(self, y: f32) -> ([f32; 3], f32) {
        match self {
            Self::Solid(c) => (c.map(f32::from), 1.0),
            Self::Alpha(c, a) => (c.map(f32::from), a),
            Self::Fade(a, y0, b, y1) => {
                let t = ((y - y0) / (y1 - y0)).clamp(0.0, 1.0);
                let c = std::array::from_fn(|i| {
                    f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t
                });
                (c, 1.0)
            }
        }
    }
}

#[derive(Clone)]
pub struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, c: Rgb) -> Self {
        Self {
            w,
            h,
            px: vec![c.map(f32::from); w * h],
        }
    }

    /// Top to bottom through the given (height, color) stops.
    pub fn sky(&mut self, stops: &[(f32, Rgb)]) {
        for y in 0..self.h {
            let at = y as f32 + 0.5;
            let i = stops.iter().rposition(|s| s.0 <= at).unwrap_or(0);
            let (a, b) = (stops[i], stops[(i + 1).min(stops.len() - 1)]);
            let c = if b.0 > a.0 {
                Ink::Fade(a.1, a.0, b.1, b.0).at(at).0
            } else {
                a.1.map(f32::from)
            };
            self.px[y * self.w..(y + 1) * self.w].fill(c);
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> Rgb {
        self.px[y * self.w + x].map(|v| v.round().clamp(0.0, 255.0) as u8)
    }

    pub fn image(&self) -> RgbImage {
        RgbImage::from_fn(self.w as u32, self.h as u32, |x, y| {
            image::Rgb(self.pixel(x as usize, y as usize))
        })
    }

    pub fn fill(&mut self, path: &Path, ink: impl Into<Ink>) {
        let ink = ink.into();
        let edges: Vec<(Point, Point)> = path
            .iter()
            .flat_map(|loop_| {
                (0..loop_.len()).map(move |i| (loop_[i], loop_[(i + 1) % loop_.len()]))
            })
            .filter(|(a, b)| a[1] != b[1])
            .collect();
        let ys = || edges.iter().flat_map(|(a, b)| [a[1], b[1]]);
        let top = ys().fold(f32::MAX, f32::min).max(0.0) as usize;
        let bottom = (ys().fold(0.0, f32::max).ceil() as usize).min(self.h);
        let mut cover = vec![0.0f32; self.w];
        let mut hits: Vec<(f32, i32)> = Vec::new();
        for y in top..bottom {
            cover.fill(0.0);
            for row in 0..ROWS {
                let at = y as f32 + (row as f32 + 0.5) / ROWS as f32;
                hits.clear();
                hits.extend(edges.iter().filter_map(|(a, b)| {
                    let (low, high, way) = if a[1] < b[1] { (a, b, 1) } else { (b, a, -1) };
                    (low[1] <= at && at < high[1]).then(|| {
                        let t = (at - low[1]) / (high[1] - low[1]);
                        (low[0] + (high[0] - low[0]) * t, way)
                    })
                }));
                hits.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0;
                for pair in hits.windows(2) {
                    winding += pair[0].1;
                    if winding != 0 {
                        span(&mut cover, pair[0].0, pair[1].0);
                    }
                }
            }
            let (c, alpha) = ink.at(y as f32 + 0.5);
            for (px, k) in self.px[y * self.w..].iter_mut().zip(&cover) {
                let k = (k / ROWS as f32).min(1.0) * alpha;
                for i in 0..3 {
                    px[i] += (c[i] - px[i]) * k;
                }
            }
        }
    }

    /// Lines along the path, `width` thick, with round joints.
    pub fn stroke(&mut self, path: &Path, width: f32, ink: impl Into<Ink>) {
        let mut out = Path::new();
        for loop_ in path {
            for i in 0..loop_.len() {
                out.extend(segment(loop_[i], loop_[(i + 1) % loop_.len()], width));
            }
        }
        self.fill(&out, ink);
    }

    pub fn line(&mut self, points: &[Point], width: f32, ink: impl Into<Ink>) {
        let mut out = Path::new();
        for pair in points.windows(2) {
            out.extend(segment(pair[0], pair[1], width));
        }
        self.fill(&out, ink);
    }

    pub fn rect(&mut self, [x, y, w, h]: [f32; 4], round: f32, ink: impl Into<Ink>) {
        self.fill(&rounded([x, y, w, h], round), ink);
    }

    pub fn circle(&mut self, center: Point, r: f32, ink: impl Into<Ink>) {
        self.fill(&vec![ring(center, r)], ink);
    }

    /// Angles in turns, clockwise from the top.
    pub fn arc(&mut self, c: Point, r: f32, (from, to): (f32, f32), width: f32, ink: impl Into<Ink>) {
        let steps = (((to - from).abs() * 72.0).ceil() as usize).max(1);
        let points: Vec<Point> = (0..=steps)
            .map(|i| polar(c, r, from + (to - from) * i as f32 / steps as f32))
            .collect();
        self.line(&points, width, ink);
    }

    /// `at` is the middle of the capitals' height. Returns the width.
    pub fn text(
        &mut self,
        at: Point,
        align: Align,
        font: Font,
        size: f32,
        text: &str,
        ink: impl Into<Ink>,
    ) -> f32 {
        let (path, width) = letters(at, align, font, size, text);
        self.fill(&path, ink);
        width
    }
}

fn span(cover: &mut [f32], from: f32, to: f32) {
    let (from, to) = (from.max(0.0), to.min(cover.len() as f32));
    if from >= to {
        return;
    }
    let (first, last) = (from as usize, (to as usize).min(cover.len() - 1));
    if first == last {
        cover[first] += to - from;
        return;
    }
    cover[first] += (first + 1) as f32 - from;
    cover[first + 1..last].iter_mut().for_each(|c| *c += 1.0);
    cover[last] += to - last as f32;
}

pub fn polar(c: Point, r: f32, turn: f32) -> Point {
    let a = (turn - 0.25) * std::f32::consts::TAU;
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

fn ring(c: Point, r: f32) -> Vec<Point> {
    let n = (r * 4.0).clamp(8.0, 96.0) as usize;
    (0..n).map(|i| polar(c, r, i as f32 / n as f32)).collect()
}

/// A thick line as a box and a round end; all turn the same way, so overlaps do not cancel.
fn segment(a: Point, b: Point, width: f32) -> [Vec<Point>; 3] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-4);
    let r = width / 2.0;
    let (nx, ny) = (-dy / len * r, dx / len * r);
    let body = vec![
        [a[0] - nx, a[1] - ny],
        [b[0] - nx, b[1] - ny],
        [b[0] + nx, b[1] + ny],
        [a[0] + nx, a[1] + ny],
    ];
    [body, ring(a, r), ring(b, r)]
}

pub fn rounded([x, y, w, h]: [f32; 4], round: f32) -> Path {
    let r = round.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return vec![vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]];
    }
    let corners = [
        ([x + w - r, y + r], 0.0),
        ([x + w - r, y + h - r], 0.25),
        ([x + r, y + h - r], 0.5),
        ([x + r, y + r], 0.75),
    ];
    let points = corners
        .into_iter()
        .flat_map(|(c, turn)| (0..=6).map(move |i| polar(c, r, turn + i as f32 / 24.0)))
        .collect();
    vec![points]
}

struct Outline {
    path: Path,
    at: Point,
    scale: [f32; 2],
    origin: Point,
}

impl Outline {
    fn place(&self, x: f32, y: f32) -> Point {
        [
            self.origin[0] + x * self.scale[0],
            self.origin[1] - y * self.scale[1],
        ]
    }

    fn curve(&mut self, point: impl Fn(f32) -> Point) {
        const STEPS: usize = 6;
        for i in 1..=STEPS {
            let [x, y] = point(i as f32 / STEPS as f32);
            let p = self.place(x, y);
            if let Some(last) = self.path.last_mut() {
                last.push(p);
            }
        }
    }
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.place(x, y);
        self.path.push(vec![p]);
        self.at = [x, y];
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.place(x, y);
        if let Some(last) = self.path.last_mut() {
            last.push(p);
        }
        self.at = [x, y];
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let a = self.at;
        self.curve(|t| {
            let u = 1.0 - t;
            [
                u * u * a[0] + 2.0 * u * t * cx + t * t * x,
                u * u * a[1] + 2.0 * u * t * cy + t * t * y,
            ]
        });
        self.at = [x, y];
    }

    fn curve_to(&mut self, bx: f32, by: f32, cx: f32, cy: f32, x: f32, y: f32) {
        let a = self.at;
        self.curve(|t| {
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [
                k[0] * a[0] + k[1] * bx + k[2] * cx + k[3] * x,
                k[0] * a[1] + k[1] * by + k[2] * cy + k[3] * y,
            ]
        });
        self.at = [x, y];
    }

    fn close(&mut self) {}
}

fn windows_font(file: &str) -> Option<Vec<u8>> {
    let root = std::env::var_os("SystemRoot")?;
    let path = std::path::Path::new(&root).join("Fonts").join(file);
    let bytes = std::fs::read(path).ok()?;
    FontRef::new(&bytes).is_ok().then_some(bytes)
}

/// The file, its variation and how much to squeeze it sideways.
fn face(font: Font) -> (FontRef<'static>, Location, f32) {
    static NARROW: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static THIN: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let own = |bytes| FontRef::new(bytes).expect("the app's own font");
    let (font, axes, squeeze): (_, &[(&str, f32)], _) = match font {
        Font::Medium => (own(crate::theme::MONTSERRAT_MEDIUM), &[], 1.0),
        Font::SemiBold => (own(crate::theme::MONTSERRAT_SEMIBOLD), &[], 1.0),
        Font::Narrow => {
            let file = NARROW.get_or_init(|| windows_font("bahnschrift.ttf"));
            match file.as_deref().and_then(|b| FontRef::new(b).ok()) {
                Some(f) => (f, &[("wght", 700.0), ("wdth", 75.0)], 1.0),
                None => (own(crate::theme::MONTSERRAT_SEMIBOLD), &[], 0.72),
            }
        }
        Font::Thin => {
            let file = THIN.get_or_init(|| windows_font("segoeuil.ttf"));
            match file.as_deref().and_then(|b| FontRef::new(b).ok()) {
                Some(f) => (f, &[], 1.0),
                None => (own(crate::theme::MONTSERRAT_MEDIUM), &[], 0.9),
            }
        }
    };
    let location = font.axes().location(axes.iter().copied());
    (font, location, squeeze)
}

/// The outlines of a line of text and its width.
pub fn letters(at: Point, align: Align, font: Font, size: f32, text: &str) -> (Path, f32) {
    let (font, location, squeeze) = face(font);
    let size_ = Size::new(size);
    let (map, metrics) = (font.charmap(), font.glyph_metrics(size_, &location));
    let glyphs: Vec<_> = text.chars().filter_map(|c| map.map(c)).collect();
    let advance = |g| metrics.advance_width(g).unwrap_or(0.0) * squeeze;
    let width: f32 = glyphs.iter().map(|&g| advance(g)).sum();
    let capitals = font
        .metrics(size_, &location)
        .cap_height
        .unwrap_or(size * 0.7);
    let mut x = match align {
        Align::Left => at[0],
        Align::Center => at[0] - width / 2.0,
        Align::Right => at[0] - width,
    };
    let mut pen = Outline {
        path: Path::new(),
        at: [0.0; 2],
        scale: [squeeze, 1.0],
        origin: [x, at[1] + capitals / 2.0],
    };
    let outlines = font.outline_glyphs();
    for g in glyphs {
        pen.origin[0] = x;
        if let Some(glyph) = outlines.get(g) {
            let _ = glyph.draw(DrawSettings::unhinted(size_, &location), &mut pen);
        }
        x += advance(g);
    }
    (pen.path, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_covers_exactly_its_pixels() {
        let mut c = Canvas::new(10, 10, [0; 3]);
        c.rect([2.0, 3.0, 4.5, 2.0], 0.0, [200, 100, 0]);
        assert_eq!(c.pixel(2, 3), [200, 100, 0]);
        assert_eq!(c.pixel(6, 4), [100, 50, 0], "half a pixel");
        assert_eq!(c.pixel(1, 3), [0; 3]);
        assert_eq!(c.pixel(2, 5), [0; 3]);
    }

    #[test]
    fn shapes_past_the_edges_are_cut() {
        let mut c = Canvas::new(8, 8, [0; 3]);
        c.circle([0.0, 0.0], 30.0, [255; 3]);
        assert_eq!(c.pixel(7, 7), [255; 3]);
        c.rect([-5.0, -5.0, 3.0, 3.0], 1.0, [9; 3]);
        c.rect([20.0, 20.0, 3.0, 3.0], 1.0, [9; 3]);
        assert_eq!(c.pixel(0, 0), [255; 3]);
    }

    #[test]
    fn text_keeps_its_holes_and_is_centered() {
        let mut c = Canvas::new(60, 60, [0; 3]);
        c.text([30.0, 30.0], Align::Center, Font::SemiBold, 50.0, "0", [255; 3]);
        assert_eq!(c.pixel(30, 30), [0; 3], "inside of the zero");
        let lit = |x: usize| (0..60).any(|y| c.pixel(x, y)[0] > 128);
        let left = (0..60).position(lit).unwrap();
        let right = 59 - (0..60).rev().position(lit).unwrap();
        assert!((left as i32 - (59 - right) as i32).abs() <= 2, "{left} {right}");
    }
}
