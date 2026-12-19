//! Common base of the minigames (Extras > Minigames): the screen as palette indices, the
//! buttons read from the real keyboard, key auto-repeat and what every game provides.
//!
//! The game runs in the app; each frame goes to the keyboard screen through the project
//! firmware's video (v6 onward, cable only, `gmk87_proto::video`), which takes 4×4-pixel blocks
//! with **two colors each**. Games draw on a grid aligned to those blocks so nothing smears.

use std::time::{Duration, Instant};

use gmk87_proto::lighting::Rgb;
use gmk87_proto::video;
use image::RgbImage;

use crate::font;

/// Area the video covers: 240 × 132 (the screen has 135 rows; 1 at the top and 2 at the
/// bottom stay black).
pub const W: usize = video::WIDTH;
pub const H: usize = video::HEIGHT;

/// Palette indices shared by the games. Index 0 must be black: the video starts with a black
/// screen and the encoder assumes so.
pub mod color {
    pub const BLACK: u8 = 0;
    pub const WHITE: u8 = 1;
    pub const DIM: u8 = 2;
    pub const FRAME: u8 = 3;
    pub const GHOST: u8 = 4;
    pub const RED: u8 = 5;
    pub const GOLD: u8 = 6;
    /// Seven bright colors for pieces; each has a darker shade at `+ SHADE`.
    pub const BRIGHT: u8 = 10;
    pub const SHADE: u8 = 10;
}

const BASE: [Rgb; 7] = [
    [0, 0, 0],
    [240, 240, 240],
    [110, 110, 125],
    [60, 60, 80],
    [90, 90, 105],
    [255, 70, 70],
    [255, 190, 60],
];

/// Bright colors (rose, teal, amber, sky, lime, violet, coral).
const BRIGHT: [Rgb; 7] = [
    [255, 105, 180],
    [60, 210, 190],
    [255, 170, 50],
    [90, 160, 255],
    [150, 215, 70],
    [175, 120, 255],
    [255, 120, 90],
];

/// The full 256-color palette sent to the keyboard.
pub fn palette() -> [Rgb; 256] {
    let mut p = [[0; 3]; 256];
    p[..BASE.len()].copy_from_slice(&BASE);
    for (i, c) in BRIGHT.iter().enumerate() {
        p[usize::from(color::BRIGHT) + i] = *c;
        p[usize::from(color::BRIGHT + color::SHADE) + i] =
            c.map(|v| (u16::from(v) * 55 / 100) as u8);
    }
    p
}

/// Color of a palette index.
pub fn rgb(index: u8) -> Rgb {
    palette()[usize::from(index)]
}

/// One frame, as palette indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub px: Vec<u8>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            px: vec![color::BLACK; W * H],
        }
    }
}

impl Canvas {
    pub fn clear(&mut self) {
        self.px.fill(color::BLACK);
    }

    /// Filled rectangle; whatever falls outside is clipped.
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u8) {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + w).min(W as i32), (y + h).min(H as i32));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = yy as usize * W;
            self.px[row + x0 as usize..row + x1 as usize].fill(c);
        }
    }

    #[cfg(test)]
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.px[y * W + x]
    }

    /// Text in the 5×7 font (uppercase; accents are dropped).
    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, c: u8) {
        let mut cx = x;
        for ch in text.chars() {
            for (row, bits) in font::glyph_rows(ch).iter().enumerate() {
                for col in 0..font::GLYPH_W as i32 {
                    if bits & (0x10 >> col) != 0 {
                        self.rect(cx + col * scale, y + row as i32 * scale, scale, scale, c);
                    }
                }
            }
            cx += (font::GLYPH_W as i32 + 1) * scale;
        }
    }

    /// Text centered in the span `x .. x + w`.
    pub fn text_centered(&mut self, x: i32, w: i32, y: i32, text: &str, scale: i32, c: u8) {
        let tw = font::text_width(text, scale as u32) as i32;
        self.text(x + (w - tw) / 2, y, text, scale, c);
    }

    /// The whole screen (240 × 135) in color, as the keyboard shows it: for the app's mirror.
    pub fn to_image(&self) -> RgbImage {
        let palette = palette();
        let mut img = RgbImage::new(W as u32, gmk87_proto::DISPLAY_HEIGHT as u32);
        for (i, &c) in self.px.iter().enumerate() {
            let (x, y) = ((i % W) as u32, (i / W) as u32 + 1);
            img.put_pixel(x, y, image::Rgb(palette[usize::from(c)]));
        }
        img
    }
}

/// What the player presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Button {
    Left,
    Right,
    Up,
    Down,
    /// Main action (rotate clockwise, in GMblocK).
    Action,
    /// Second action (rotate counterclockwise).
    Back,
    /// Drop or fire.
    Drop,
    Pause,
    Start,
}

/// Button for a key (HID code, as the keyboard sends it). Arrows and WASD move, X/Z and the
/// rotary knob act, space drops, Esc/P pause and Enter starts.
pub fn button(hid: u16) -> Option<Button> {
    Some(match hid {
        0x50 | 0x04 => Button::Left,
        0x4F | 0x07 => Button::Right,
        0x52 | 0x1A => Button::Up,
        0x51 | 0x16 => Button::Down,
        0x1B | 0xA9 => Button::Action,
        0x1D | 0xAA => Button::Back,
        0x2C | 0xA8 => Button::Drop,
        0x29 | 0x13 => Button::Pause,
        0x28 | 0x58 => Button::Start,
        _ => return None,
    })
}

/// Auto-repeat of a held button: first repeat after `delay`, then one every `every`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeat {
    pub delay: Duration,
    pub every: Duration,
}

/// Held buttons and when each repeats. Windows' own key repeat is ignored: each game sets its
/// pace.
#[derive(Debug, Default)]
pub struct Controls {
    held: Vec<(Button, Option<Instant>)>,
}

impl Controls {
    /// A key went down or up. Returns the button to deliver now (only on the first press).
    pub fn key(
        &mut self,
        b: Button,
        down: bool,
        now: Instant,
        repeat: Option<Repeat>,
    ) -> Option<Button> {
        let held = self.held.iter().position(|(h, _)| *h == b);
        match (down, held) {
            (true, None) => {
                self.held.push((b, repeat.map(|r| now + r.delay)));
                Some(b)
            }
            (false, Some(i)) => {
                self.held.remove(i);
                None
            }
            _ => None,
        }
    }

    /// Buttons whose repeat is due.
    pub fn due(&mut self, now: Instant, repeat: impl Fn(Button) -> Option<Repeat>) -> Vec<Button> {
        let mut out = Vec::new();
        for (b, next) in &mut self.held {
            if let (Some(t), Some(r)) = (*next, repeat(*b)) {
                if now >= t {
                    out.push(*b);
                    *next = Some(now + r.every);
                }
            }
        }
        out
    }

    /// Nothing held (focus lost, game paused).
    pub fn clear(&mut self) {
        self.held.clear();
    }

    /// When the next repeat is due, to schedule the next repaint.
    pub fn next_due(&self) -> Option<Instant> {
        self.held.iter().filter_map(|(_, t)| *t).min()
    }
}

/// Stage of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for Enter.
    Ready,
    Playing,
    Paused,
    Over,
}

/// Keyboard lights during a game: all keys in `base`, the game's keys in `keys`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glow {
    pub base: Rgb,
    pub keys: Rgb,
}

/// What every minigame provides. The app reads the keys, calls `press`/`update` and sends
/// whatever `draw` produces.
pub trait Game {
    fn press(&mut self, b: Button, now: Instant);
    /// How a held button repeats (`None`: it does not).
    fn repeat(&self, b: Button) -> Option<Repeat>;
    fn update(&mut self, now: Instant);
    /// The frame; `best` is the saved record.
    fn draw(&self, canvas: &mut Canvas, best: u32);
    fn phase(&self) -> Phase;
    fn score(&self) -> u32;
    /// Pauses (the window lost focus).
    fn pause(&mut self, now: Instant);
    fn glow(&self, now: Instant) -> Glow;
    /// When the game needs the next update even without keys (gravity, animations).
    fn next_update(&self) -> Option<Instant>;
}

/// Small random generator (xorshift), enough for shuffling pieces.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn from_clock() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
        Self::new(nanos)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Number in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_is_index_zero() {
        assert_eq!(palette()[0], [0, 0, 0]);
        assert_eq!(rgb(color::BRIGHT), BRIGHT[0]);
        assert_ne!(rgb(color::BRIGHT + color::SHADE), BRIGHT[0]);
    }

    #[test]
    fn rect_and_text_are_clipped() {
        let mut c = Canvas::default();
        c.rect(-5, -5, 10, 10, color::WHITE);
        assert_eq!(c.get(4, 4), color::WHITE);
        assert_eq!(c.get(5, 5), color::BLACK);
        c.rect(235, 128, 50, 50, color::RED);
        assert_eq!(c.get(W - 1, H - 1), color::RED);
        c.text(230, 128, "WW", 2, color::GOLD);
        let img = c.to_image();
        assert_eq!(img.height(), 135);
        assert_eq!(*img.get_pixel(0, 0), image::Rgb(rgb(color::BLACK)));
        assert_eq!(*img.get_pixel(0, 1), image::Rgb(rgb(color::WHITE)));
    }

    #[test]
    fn held_keys_repeat_at_the_game_pace() {
        let t0 = Instant::now();
        let r = Repeat {
            delay: Duration::from_millis(150),
            every: Duration::from_millis(50),
        };
        let mut c = Controls::default();
        assert_eq!(c.key(Button::Left, true, t0, Some(r)), Some(Button::Left));
        // The system's own repeat is ignored.
        assert_eq!(c.key(Button::Left, true, t0, Some(r)), None);
        let rep = |_| Some(r);
        assert!(c.due(t0 + Duration::from_millis(100), rep).is_empty());
        assert_eq!(c.due(t0 + Duration::from_millis(150), rep), [Button::Left]);
        assert!(c.due(t0 + Duration::from_millis(180), rep).is_empty());
        assert_eq!(c.due(t0 + Duration::from_millis(200), rep), [Button::Left]);
        c.key(Button::Left, false, t0, None);
        assert!(c.due(t0 + Duration::from_secs(1), rep).is_empty());
    }

    #[test]
    fn keys_map_to_buttons() {
        assert_eq!(button(0x50), Some(Button::Left));
        assert_eq!(button(0xA9), Some(Button::Action));
        assert_eq!(button(0x2C), Some(Button::Drop));
        assert_eq!(button(0x05), None);
    }
}
