//! Clawd, the pixel mascot of the Claude Code hook, drawn in code: twelve characters, each a short
//! animation that loops. The art is made of cells of 4 px (60×33 of them), which move by the pixel.
//! Changed something? Run `BetterGMK87 export-anim assets/anim` and look at `clawd-frames.png`.

use std::f32::consts::{PI, TAU};

use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

use crate::claude::ClaudeState;
use crate::i18n::t;

/// One delay for every scene: the keyboard has a single value.
pub const DELAY_MS: u16 = 80;
/// Three scenes (one per Claude Code state) fit in the keyboard with room for other screens.
pub const FRAMES: usize = 20;
const _: () = assert!(ClaudeState::ALL.len() * FRAMES <= gmk87_proto::MAX_TOTAL_FRAMES);

const W: u32 = 240;
const H: u32 = 135;
const CELL: f32 = 4.0;
/// The first row below the feet.
const GROUND: f32 = 31.0;

type Color = [u8; 3];

const ORANGE: Color = [255, 124, 77];
const SHADE: Color = [190, 78, 48];
const INK: Color = [20, 18, 22];
const DARK: Color = [38, 37, 44];
const GRAY: Color = [84, 82, 92];
const WHITE: Color = [252, 250, 245];
const CREAM: Color = [255, 236, 208];
const YELLOW: Color = [255, 200, 61];
const GOLD: Color = [214, 148, 32];
const RED: Color = [222, 58, 62];
const WOOD: Color = [104, 62, 44];
const BLUE: Color = [32, 68, 138];
const NAVY: Color = [14, 34, 82];
const GREEN: Color = [92, 200, 98];
const PINK: Color = [240, 98, 160];
const SKY: Color = [80, 176, 232];

/// Colors of the letters in the sprites; `.` is transparent.
fn ink(letter: char) -> Option<Color> {
    Some(match letter {
        'o' => ORANGE,
        's' => SHADE,
        'k' => DARK,
        'g' => GRAY,
        'h' => [118, 104, 94],
        'm' => [84, 75, 70],
        'l' => [212, 222, 222],
        'w' => WHITE,
        't' => [221, 209, 203],
        'c' => CREAM,
        'n' => [222, 184, 134],
        'b' => WOOD,
        'y' => YELLOW,
        'Y' => GOLD,
        'r' => RED,
        'R' => [160, 34, 46],
        'B' => BLUE,
        'D' => NAVY,
        'G' => GREEN,
        'q' => [70, 104, 128],
        'P' => PINK,
        'S' => SKY,
        'x' => INK,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    Coding,
    Detective,
    Wizard,
    Chef,
    Builder,
    Scientist,
    Question,
    Bellhop,
    Fishing,
    Sleeping,
    Party,
    Music,
}

impl Scene {
    pub const ALL: [Scene; 12] = [
        Scene::Coding,
        Scene::Detective,
        Scene::Wizard,
        Scene::Chef,
        Scene::Builder,
        Scene::Scientist,
        Scene::Question,
        Scene::Bellhop,
        Scene::Fishing,
        Scene::Sleeping,
        Scene::Party,
        Scene::Music,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Scene::Coding => t("Coding with coffee"),
            Scene::Detective => t("Detective"),
            Scene::Wizard => t("Wizard"),
            Scene::Chef => t("Chef"),
            Scene::Builder => t("Builder"),
            Scene::Scientist => t("Scientist"),
            Scene::Question => t("Asking"),
            Scene::Bellhop => t("Ringing the bell"),
            Scene::Fishing => t("Fishing"),
            Scene::Sleeping => t("Sleeping"),
            Scene::Party => t("Party"),
            Scene::Music => t("Listening to music"),
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Scene::Coding => "clawd-coding.gif",
            Scene::Detective => "clawd-detective.gif",
            Scene::Wizard => "clawd-wizard.gif",
            Scene::Chef => "clawd-chef.gif",
            Scene::Builder => "clawd-builder.gif",
            Scene::Scientist => "clawd-scientist.gif",
            Scene::Question => "clawd-question.gif",
            Scene::Bellhop => "clawd-bellhop.gif",
            Scene::Fishing => "clawd-fishing.gif",
            Scene::Sleeping => "clawd-sleeping.gif",
            Scene::Party => "clawd-party.gif",
            Scene::Music => "clawd-music.gif",
        }
    }

    fn background(self) -> Color {
        match self {
            Scene::Coding => [178, 214, 224],
            Scene::Detective => [232, 220, 190],
            Scene::Wizard => [208, 196, 236],
            Scene::Chef => [160, 212, 190],
            Scene::Builder => [186, 214, 240],
            Scene::Scientist => [240, 226, 168],
            Scene::Question => [190, 222, 168],
            Scene::Bellhop => [186, 196, 238],
            Scene::Fishing => [180, 224, 244],
            Scene::Sleeping => [30, 34, 70],
            Scene::Party => [62, 40, 92],
            Scene::Music => [152, 218, 212],
        }
    }

    pub fn frames(self) -> Vec<RgbImage> {
        (0..FRAMES).map(|i| self.frame(i)).collect()
    }

    /// One frame; `i` goes around.
    pub fn frame(self, i: usize) -> RgbImage {
        let p = (i % FRAMES) as f32 / FRAMES as f32;
        let mut art = Art {
            img: RgbImage::from_pixel(W, H, Rgb(self.background())),
            warp: STILL,
        };
        match self {
            Scene::Coding => coding(&mut art, p),
            Scene::Detective => detective(&mut art, p),
            Scene::Wizard => wizard(&mut art, p),
            Scene::Chef => chef(&mut art, p),
            Scene::Builder => builder(&mut art, p),
            Scene::Scientist => scientist(&mut art, p),
            Scene::Question => question(&mut art, p),
            Scene::Bellhop => bellhop(&mut art, p),
            Scene::Fishing => fishing(&mut art, p),
            Scene::Sleeping => sleeping(&mut art, p),
            Scene::Party => party(&mut art, p),
            Scene::Music => music(&mut art, p),
        }
        art.img
    }

    pub fn write_gif(self, path: &std::path::Path) -> image::ImageResult<()> {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, DynamicImage, Frame};

        let file = std::fs::File::create(path)?;
        let mut encoder = GifEncoder::new_with_speed(file, 10);
        encoder.set_repeat(Repeat::Infinite)?;
        encoder.encode_frames(self.frames().into_iter().map(|f| {
            Frame::from_parts(
                DynamicImage::ImageRgb8(f).into_rgba8(),
                0,
                0,
                Delay::from_numer_denom_ms(u32::from(DELAY_MS), 1),
            )
        }))
    }
}

// The grid

/// Bends everything that belongs to Clawd at once, so that hat, hands and props follow the body.
/// The feet stay where they are.
#[derive(Debug, Clone, Copy)]
struct Warp {
    /// The column that does not move.
    middle: f32,
    /// Taller (and thinner) above zero, squashed below.
    stretch: f32,
    /// How far the top of the body goes to the right, in cells.
    lean: f32,
    /// Off the ground, in cells.
    hop: f32,
}

const STILL: Warp = Warp {
    middle: 0.0,
    stretch: 0.0,
    lean: 0.0,
    hop: 0.0,
};

/// Positions are in cells but do not need to be whole: movement is by the pixel.
struct Art {
    img: RgbImage,
    warp: Warp,
}

impl Art {
    fn pixel(&self, x: f32, y: f32) -> (f32, f32) {
        let w = &self.warp;
        let up = GROUND - y;
        let x = w.middle + (x - w.middle) * (1.0 - 0.8 * w.stretch) + w.lean * up / 15.0;
        let y = GROUND - up * (1.0 + w.stretch) - w.hop;
        // One pixel of margin at the top.
        (x * CELL, 1.0 + y * CELL)
    }

    /// Never touches the edges of the screen.
    fn put(&mut self, x: i32, y: i32, color: Color) {
        if (1..W as i32 - 1).contains(&x) && (1..H as i32 - 1).contains(&y) {
            self.img.put_pixel(x as u32, y as u32, Rgb(color));
        }
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        // Row by row: each one leans a little more than the one below.
        let mut done = 0.0;
        while done < h {
            let step = (h - done).min(1.0);
            let (x0, y0) = self.pixel(x, y + done);
            let (x1, _) = self.pixel(x + w, y + done);
            let (_, y1) = self.pixel(x, y + done + step);
            for py in y0.round() as i32..y1.round() as i32 {
                for px in x0.round() as i32..x1.round() as i32 {
                    self.put(px, py, color);
                }
            }
            done += step;
        }
    }

    fn dot(&mut self, x: f32, y: f32, color: Color) {
        self.rect(x, y, 1.0, 1.0, color);
    }

    fn sprite(&mut self, x: f32, y: f32, rows: &[&str]) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, letter) in row.chars().enumerate() {
                if let Some(color) = ink(letter) {
                    self.dot(x + dx as f32, y + dy as f32, color);
                }
            }
        }
    }

    /// A sprite turned by `degrees` (clockwise) around its `pivot`, which lands on `at`.
    fn turned(&mut self, at: (f32, f32), rows: &[&str], pivot: (f32, f32), degrees: f32) {
        let (cx, cy) = self.pixel(at.0, at.1);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let wide = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let reach = ((wide.max(rows.len()) + 1) as f32 * CELL * 1.5) as i32;
        for py in cy as i32 - reach..=cy as i32 + reach {
            for px in cx as i32 - reach..=cx as i32 + reach {
                let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                let col = (dx * cos + dy * sin) / CELL + pivot.0;
                let row = (dy * cos - dx * sin) / CELL + pivot.1;
                if col < 0.0 || row < 0.0 {
                    continue;
                }
                let letter = rows
                    .get(row as usize)
                    .and_then(|r| r.as_bytes().get(col as usize));
                if let Some(color) = letter.and_then(|&l| ink(l as char)) {
                    self.put(px, py, color);
                }
            }
        }
    }

    /// The shadow on the ground, darker than the background around it.
    fn shadow(&mut self, middle: f32, w: f32) {
        let warp = std::mem::replace(&mut self.warp, STILL);
        let dim = self
            .img
            .get_pixel(0, 0)
            .0
            .map(|c| (u16::from(c) * 4 / 5) as u8);
        let x = middle - w / 2.0;
        self.rect(x + 1.0, GROUND - 1.0, w - 2.0, 1.0, dim);
        self.rect(x, GROUND, w, 1.0, dim);
        self.rect(x + 2.0, GROUND + 1.0, w - 4.0, 1.0, dim);
        self.warp = warp;
    }

    /// A small cross around a point; `size` from 0 (nothing) to 1.
    fn sparkle(&mut self, x: f32, y: f32, size: f32, color: Color) {
        if size < 0.1 {
            return;
        }
        let (long, thin) = (1.5 * size, 0.5 * size.max(0.5));
        self.rect(x - long, y - thin, 2.0 * long, 2.0 * thin, color);
        self.rect(x - thin, y - long, 2.0 * thin, 2.0 * long, color);
    }

    /// A square around a point.
    fn puff(&mut self, x: f32, y: f32, size: f32, color: Color) {
        self.rect(x - size / 2.0, y - size / 2.0, size, size, color);
    }
}

// Movement. `p` is how much of the loop has gone by (0 to 1).

/// Goes from -1 to 1 and back, `times` per loop (whole, or the loop jumps).
fn wave(p: f32, times: f32, delay: f32) -> f32 {
    (TAU * (p * times - delay)).sin()
}

/// 0, rises softly to 1 at `at` and goes back; `width` is the share of the loop it takes.
fn bump(p: f32, at: f32, width: f32) -> f32 {
    let mut d = (p - at).abs();
    d = d.min(1.0 - d) / (width / 2.0);
    if d < 1.0 {
        0.5 + 0.5 * (d * PI).cos()
    } else {
        0.0
    }
}

/// The age (0 to 1) of something that is born once per loop.
fn age(p: f32, born: f32) -> f32 {
    (p - born).rem_euclid(1.0)
}

/// Height (0 to 1) of something thrown up between `from` and `to`.
fn toss(p: f32, from: f32, to: f32) -> f32 {
    let t = (p - from) / (to - from);
    if (0.0..1.0).contains(&t) {
        4.0 * t * (1.0 - t)
    } else {
        0.0
    }
}

// Clawd. He has no mouth (user decision, 2026-12-30): what he feels is all in the eyes.

#[derive(Debug, Clone, Copy, PartialEq)]
enum Eye {
    /// 1 is wide open, 0 is closed.
    Open(f32),
    Happy,
    Asleep,
    /// Tight, as in `> <`.
    Squeezed,
    Wink,
}

#[derive(Debug, Clone, Copy)]
struct Clawd {
    x: f32,
    stretch: f32,
    lean: f32,
    hop: f32,
    eyes: (Eye, Eye),
    /// Where the eyes point, in cells: right and down.
    look: (f32, f32),
    /// Degrees; 0 is straight out and positive is up.
    left: f32,
    right: f32,
}

/// The first row of the body: hats are drawn from here up.
const TOP: f32 = GROUND - 15.0;
const BODY_W: f32 = 19.0;
const BODY: [&str; 15] = [
    "..sssoooooooooooooo",
    ".ssoooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "ssooooooooooooooooo",
    "sssoooooooooooooooo",
    ".ssooooosssssoooooo",
    "..so.soo.....so.soo",
    "..so.soo.....so.soo",
    "..so.soo.....so.soo",
];

impl Clawd {
    fn at(x: f32) -> Self {
        Self {
            x,
            stretch: 0.0,
            lean: 0.0,
            hop: 0.0,
            eyes: (Eye::Open(1.0), Eye::Open(1.0)),
            look: (0.0, 0.0),
            left: 0.0,
            right: 0.0,
        }
    }

    fn eyes(&mut self, eye: Eye) {
        self.eyes = (eye, eye);
    }

    /// What is drawn from now on moves with him.
    fn hold(&self, art: &mut Art) {
        art.warp = Warp {
            middle: self.x + BODY_W / 2.0,
            stretch: self.stretch,
            lean: self.lean,
            hop: self.hop,
        };
    }

    /// Body, arms and eyes; `art` stays bent like him, for the hat and what he holds.
    fn draw(&self, art: &mut Art) {
        self.hold(art);
        self.left_arm(art);
        art.sprite(self.x, TOP, &BODY);
        // Again without the outline, to join the arm to the body.
        art.rect(self.x, TOP + 6.0, 3.0, 2.0, ORANGE);
        self.right_arm(art);
        let (x, y) = (self.x + 5.0 + self.look.0, TOP + 3.0 + self.look.1);
        self.eye(art, x, y, self.eyes.0, false);
        self.eye(art, x + 9.0, y, self.eyes.1, true);
    }

    /// A point of the arm, from the shoulder (0) to the hand (1). A raised arm is longer, or it
    /// would be lost against the body.
    fn reach(&self, right: bool, far: f32) -> (f32, f32) {
        let degrees = if right { self.right } else { self.left };
        let (sin, cos) = degrees.to_radians().sin_cos();
        let far = far * (3.0 + 2.2 * sin.max(0.0));
        let y = TOP + 7.0 - sin * far;
        let out = 1.0 - 1.4 * sin.max(0.0);
        if right {
            (self.x + BODY_W - out + cos * far, y)
        } else {
            (self.x + out - cos * far, y)
        }
    }

    /// The middle of the hand.
    fn hand(&self, right: bool) -> (f32, f32) {
        self.reach(right, 1.0)
    }

    fn left_arm(&self, art: &mut Art) {
        for (dx, dy, color) in [(-0.8, 0.8, SHADE), (0.0, 0.0, ORANGE)] {
            for far in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let (x, y) = self.reach(false, far);
                let size = if far > 0.9 { 2.2 } else { 2.8 };
                art.puff(x + dx, y + dy, size, color);
            }
        }
    }

    fn right_arm(&self, art: &mut Art) {
        for (dy, color) in [(0.9, SHADE), (0.0, ORANGE)] {
            for far in [0.0, 0.25, 0.5, 0.75, 1.0] {
                // The shadow is only on the arm, not on the body.
                if color == SHADE && far < 0.5 {
                    continue;
                }
                let (x, y) = self.reach(true, far);
                let size = if far > 0.9 { 2.2 } else { 2.8 };
                art.puff(x, y + dy, size, color);
            }
        }
    }

    fn eye(&self, art: &mut Art, x: f32, y: f32, eye: Eye, right: bool) {
        match eye {
            Eye::Open(open) => {
                let h = (3.0 * open).max(0.7);
                art.rect(x, y + (3.0 - h) * 0.6, 2.0, h, INK);
                if open > 0.7 {
                    art.rect(x + 1.0, y + (3.0 - h) * 0.6, 1.0, 1.0, WHITE);
                }
            }
            Eye::Happy => art.sprite(x - 1.0, y + 0.5, &[".xx.", "x..x"]),
            Eye::Asleep => art.sprite(x - 1.0, y + 1.0, &["x..x", ".xx."]),
            Eye::Squeezed if right => art.sprite(x - 0.5, y, &[".xx", "xx.", ".xx"]),
            Eye::Squeezed => art.sprite(x - 0.5, y, &["xx.", ".xx", "xx."]),
            Eye::Wink => art.sprite(x - 1.0, y + 1.0, &[".xx", "xx."]),
        }
    }
}

/// Eyes that close for a moment at `at`.
fn blink(p: f32, at: f32) -> Eye {
    Eye::Open(1.0 - bump(p, at, 0.22))
}

// Working

fn coding(art: &mut Art, p: f32) {
    art.shadow(30.0, 47.0);
    let mut clawd = Clawd::at(19.0);
    clawd.stretch = 0.03 * wave(p, 1.0, 0.0);
    clawd.lean = 0.5 * wave(p, 1.0, 0.25);
    clawd.eyes(Eye::Happy);
    clawd.look.1 = 0.3 * wave(p, 2.0, 0.0);
    clawd.left = -4.0 + 7.0 * wave(p, 1.0, 0.1);
    clawd.right = -8.0 + 12.0 * wave(p, 4.0, 0.0);
    clawd.draw(art);

    let (hx, hy) = clawd.hand(false);
    let (x, y) = (hx - 8.0, hy - 4.0);
    art.sprite(
        x,
        y,
        &[
            ".cccccc.", "nbbbbbbc", "ncbbbbcc", "ncccccco", "ncccccco", "ncccccco", "nccccccc",
            ".nnnnnn.",
        ],
    );
    for k in 0..3 {
        let a = age(p, k as f32 / 3.0);
        art.puff(
            x + 4.0 + 1.2 * (TAU * (a + k as f32 / 3.0)).sin(),
            y - 1.0 - 9.0 * a,
            1.5 * (PI * a).sin(),
            WHITE,
        );
    }

    art.warp = STILL;
    let y = GROUND - 9.0;
    art.sprite(
        35.0,
        y,
        &[
            "...ggggggggggggggg",
            "...kkkkkkkkkkkkkkk",
            "..kkkkkkkkkkkkkkk.",
            "..kkkkkkkkkkkkkkk.",
            "..kkkkkkkkkkkkkk..",
            ".kkkkkkkkkkkkkkk..",
            ".kkkkkkkkkkkkkk...",
            "gkkkkkkkkkkkkkk...",
            "kkkkkkkkkkkkkkk...",
        ],
    );
    // A prompt on the lid, with its cursor.
    art.sprite(41.0, y + 3.0, &["w.", ".w", "w."]);
    if p < 0.5 {
        art.rect(44.0, y + 5.0, 2.0, 1.0, WHITE);
    }
}

fn detective(art: &mut Art, p: f32) {
    art.shadow(28.0, 34.0);
    // He leans to look closer and comes back.
    let near = 0.5 - 0.5 * (TAU * p).cos();
    let mut clawd = Clawd::at(16.0);
    clawd.stretch = 0.025 * wave(p, 2.0, 0.0);
    clawd.lean = 1.6 * near;
    clawd.look = (0.9 * near, 0.4 * near);
    clawd.eyes = (blink(p, 0.86), Eye::Open(0.3));
    clawd.left = -10.0 * near;
    clawd.right = 4.0 + 10.0 * wave(p, 1.0, 0.0);
    clawd.draw(art);
    art.sprite(
        14.0,
        TOP - 10.0 - 0.3 * near,
        &[
            ".......kk...kk........",
            "........hkkkh.........",
            "......kkkhhhkkk.......",
            ".....kkmhhhhhmkk......",
            "....kkmmhhhhhhmkkk....",
            "...kkkmhhhhhmhmmhmk...",
            "...kkmhhhhhhmhmmhmk...",
            "..kkkmhmmmmhmmmmmhkk..",
            "..hhmmkkkkkkkkkkkhhk..",
            ".hhhmkkhhhhhhhhhhhhkk.",
            "kkkkkkohhhhhhhhhhhhkkk",
            "..ssookkkkkkkkkkkkko..",
        ],
    );
    let at = clawd.hand(true);
    art.turned(
        at,
        &[
            "...kkkkk..",
            "..kmlwlmk.",
            ".kmlwllwmk",
            ".klwllwllk",
            ".kllllllwk",
            ".kmlllllmk",
            "..kmlllmk.",
            "...kkkkk..",
            "..kk......",
            "..kk......",
            ".kk.......",
            ".kk.......",
        ],
        (2.0, 11.0),
        6.0 + 12.0 * wave(p, 1.0, 0.1),
    );
    art.puff(at.0, at.1, 2.6, ORANGE);
}

fn wizard(art: &mut Art, p: f32) {
    art.shadow(26.0, 30.0);
    let mut clawd = Clawd::at(15.0);
    clawd.stretch = 0.03 * wave(p, 1.0, 0.0);
    clawd.lean = 0.7 * wave(p, 1.0, 0.2);
    let wink = bump(p, 0.45, 0.5) > 0.4;
    clawd.eyes = (
        Eye::Open(1.0),
        if wink { Eye::Wink } else { blink(p, 0.45) },
    );
    clawd.look = (0.4 * wave(p, 1.0, 0.0), 0.0);
    clawd.left = 6.0 * wave(p, 1.0, 0.3);
    clawd.right = 38.0 + 12.0 * wave(p, 1.0, 0.0);
    clawd.draw(art);
    art.sprite(
        13.0,
        TOP - 13.0 + 0.3 * wave(p, 1.0, 0.35),
        &[
            "......BBBBB............",
            ".....BBBBBBB...........",
            "....BBBDDBBBB..........",
            "....DD.DDBBBBB.........",
            ".......DDBBBBBB........",
            ".......DBBBBBBB........",
            "......DDDBBBBBBB.......",
            "......DDBBBBBBBB.......",
            ".....DDBBBBBBBBBB......",
            ".....nncccccccccc......",
            ".....nnccccccccccc.....",
            "...BBDDBBBBBBBBBBBBB...",
            ".DDDDDBBBBBBBBBBBBBBBB.",
            "DDDDDDDDDDDDDDDDDDDDDDD",
            "..D.................D..",
        ],
    );

    let at = clawd.hand(true);
    let tilt = 28.0 + 16.0 * wave(p, 1.0, 0.08);
    art.turned(
        at,
        &[
            ".y.", "yyy", ".y.", ".b.", ".b.", ".b.", ".b.", ".b.", ".b.", ".b.",
        ],
        (1.5, 9.0),
        tilt,
    );
    art.puff(at.0, at.1, 2.4, ORANGE);
    // The sparkles fly away from the star.
    let (sin, cos) = tilt.to_radians().sin_cos();
    let star = (at.0 + 7.5 * sin, at.1 - 7.5 * cos);
    for k in 0..7 {
        let a = age(p, k as f32 / 7.0);
        let way = (-150.0 + 41.0 * k as f32).to_radians();
        let far = 2.0 + 5.5 * a;
        art.sparkle(
            star.0 + way.cos() * far,
            star.1 + way.sin() * far + 2.0 * a * a,
            (PI * a).sin(),
            if k % 3 == 1 { WHITE } else { YELLOW },
        );
    }
}

fn chef(art: &mut Art, p: f32) {
    art.shadow(27.0, 38.0);
    // Down to gather strength, up with the toss, and a soft catch.
    let dip = bump(p, 0.15, 0.3) + 0.7 * bump(p, 0.88, 0.2);
    let push = bump(p, 0.35, 0.3);
    let up = toss(p, 0.3, 0.85);
    let mut clawd = Clawd::at(11.0);
    clawd.stretch = 0.045 * push - 0.05 * dip;
    clawd.lean = 0.5 * push;
    clawd.eyes(blink(p, 0.12));
    // The eyes follow the egg.
    clawd.look = (0.8, 0.4 - 1.2 * up);
    clawd.left = 14.0 * push - 6.0 * dip;
    clawd.right = 12.0 * push - 10.0 * dip;
    clawd.draw(art);
    art.sprite(24.8, TOP - 0.2 - 0.4 * up, &["..x", "xx."]);
    art.sprite(
        11.0,
        TOP - 9.0 + 0.4 * dip - 0.3 * push,
        &[
            "........wwwww......",
            "..wwww.wwwwwwww....",
            ".twwwwtwwwwwwwtwww.",
            "twwwwwwwwwwwwwwwwww",
            "twwwwwwwtwwwwwtwwww",
            ".ttwwwttwwwwwwttww.",
            "...ttttttttttttttt.",
            "...ttwwwwwwwwwwwtt.",
            "...ttttttttttttttt.",
        ],
    );
    let (hx, hy) = clawd.hand(true);
    art.sprite(
        hx,
        hy - 2.0,
        &[
            "....ggggggggggg",
            "....kkkkkkkkkkk",
            "kkggkkkkkkkkkk.",
            "kk...kkkkkkkkk.",
            "......kkkkkkk..",
        ],
    );
    let egg = ["..yyy..", ".wyyyw.", "wwwwwww"];
    art.turned((hx + 9.5, hy - 2.6 - 12.0 * up), &egg, (3.5, 1.5), {
        let t = ((p - 0.3) / 0.55).clamp(0.0, 1.0);
        360.0 * t * t * (3.0 - 2.0 * t)
    });
    for k in 0..4 {
        let a = age(p, 0.3 + k as f32 / 9.0);
        if a < 0.5 {
            let a = a * 2.0;
            let x = hx + 5.0 + 3.0 * k as f32 + a * (k as f32 - 1.5);
            art.puff(x, hy - 3.0 - 5.0 * a, 1.2 * (PI * a).sin(), YELLOW);
        }
    }
}

fn builder(art: &mut Art, p: f32) {
    art.shadow(31.0, 46.0);
    // Two strikes per loop: up slowly, a pause, and down at once.
    let q = (p * 2.0).fract();
    let turn = match q {
        q if q < 0.5 => 8.0 + 84.0 * (0.5 - 0.5 * (PI * q / 0.5).cos()),
        q if q < 0.62 => 92.0,
        q if q < 0.8 => 92.0 * (1.0 - ((q - 0.62) / 0.18).powi(2)),
        q => 8.0 * (PI * (q - 0.8) / 0.4).sin(),
    };
    let hit = bump(q, 0.82, 0.3);
    let mut clawd = Clawd::at(10.0);
    clawd.stretch = 0.04 * (turn / 92.0) - 0.07 * hit;
    clawd.lean = 1.0 * hit - 0.8 * turn / 92.0;
    clawd.look = (0.9, 0.3);
    clawd.eyes(if hit > 0.45 {
        Eye::Squeezed
    } else {
        Eye::Open(1.0)
    });
    clawd.left = 10.0 * hit;
    clawd.right = 0.55 * turn;

    art.warp = STILL;
    let y = GROUND - 5.0;
    let hot = if (0.78..1.0).contains(&q) {
        "yyyyyyy"
    } else {
        "rrrrrrr"
    };
    art.sprite(41.0, y, &[hot]);
    art.sprite(
        36.0,
        y + 1.0,
        &[
            "ggggggggggggggggg",
            ".kkkkkkkkkkkkkkk.",
            ".....kkkkkkk.....",
            "...kkkkkkkkkkk...",
            "...kkkkkkkkkkk...",
        ],
    );

    clawd.draw(art);
    art.sprite(
        9.0,
        TOP - 6.0 - 0.8 * bump(q, 0.92, 0.25),
        &[
            "........yYYy.........",
            ".....yyyyYYyyyy......",
            "...YyyyyyYYyyyyyy....",
            "..YYyyyyyYYyyyyyyy...",
            "..YYyyyyyyyyyyyyyyy..",
            ".YYyyyyyyyyyyyyyyyyyy",
            "YYYYYYYYYYYYYYYYYYYYY",
        ],
    );
    let at = clawd.hand(true);
    art.turned(
        at,
        &[
            ".............lggk",
            ".............lggk",
            ".bbbbbbbbbbbblggk",
            ".bbbbbbbbbbbblggk",
            ".............lggk",
            ".............lggk",
        ],
        (2.0, 3.0),
        -turn,
    );
    art.puff(at.0, at.1, 2.6, ORANGE);

    art.warp = STILL;
    let a = age(q, 0.8) / 0.4;
    if a < 1.0 {
        for k in 0..7 {
            let way = (-170.0 + 26.7 * k as f32).to_radians();
            let far = 3.0 + 7.0 * a.sqrt();
            art.puff(
                44.5 + way.cos() * far,
                y - 0.5 + way.sin() * far * 0.8 + 2.5 * a * a,
                1.4 * (1.0 - a),
                if k % 2 == 0 { YELLOW } else { WHITE },
            );
        }
    }
}

fn scientist(art: &mut Art, p: f32) {
    art.shadow(27.0, 32.0);
    let mut clawd = Clawd::at(13.0);
    clawd.stretch = 0.03 * wave(p, 1.0, 0.0);
    clawd.lean = 0.6 * wave(p, 1.0, 0.25);
    clawd.left = 8.0 * wave(p, 1.0, 0.2);
    clawd.right = 6.0 + 8.0 * wave(p, 2.0, 0.0);
    // The eyes are drawn inside the glasses, below.
    clawd.eyes(Eye::Open(0.0));
    clawd.draw(art);
    art.sprite(
        13.0,
        TOP - 4.0 + 0.25 * wave(p, 1.0, 0.3),
        &[
            "...w...ww....w.....",
            ".w.ww.wwww..www.ww.",
            ".wwwwwwwwwwwwwwwww.",
            "wwtwwwtwwwwtwwwtwww",
            "wt.tw..tww..tw..tww",
        ],
    );
    art.rect(13.0, TOP + 4.0, BODY_W, 1.0, DARK);
    let look = (0.9 * bump(p, 0.5, 0.9), 0.5 * wave(p, 1.0, 0.0));
    let eye = blink(p, 0.86);
    for x in [16.0, 25.0] {
        art.sprite(
            x,
            TOP + 1.0,
            &[
                ".kkkk.", "klllSk", "kllllk", "kllllk", "kSlllk", "kSSllk", ".kkkk.",
            ],
        );
        clawd.eye(art, x + 1.7 + look.0, TOP + 3.0 + look.1, eye, false);
    }

    // He swirls the flask, and it bubbles.
    let at = clawd.hand(true);
    art.turned(
        (at.0 + 0.8, at.1 + 0.5),
        &[
            "...qqqqq...",
            "....qlq....",
            "....qlq....",
            "....qlq....",
            "...qlllq...",
            "..qlllllq..",
            "..qGGGGGq..",
            ".qGGGGwGGq.",
            "qGGwGGGGGGq",
            "qGGGGGGGGGq",
            ".qqqqqqqqq.",
        ],
        (1.0, 7.5),
        9.0 * wave(p, 2.0, 0.1),
    );
    art.puff(at.0, at.1, 2.6, ORANGE);
    for k in 0..4 {
        let a = age(p, k as f32 / 4.0);
        art.puff(
            at.0 + 5.3 + 3.4 * (2.4 * k as f32).sin() * a + 0.8 * (TAU * a).sin(),
            at.1 - 8.0 - 10.0 * a,
            0.4 + 1.5 * (PI * a).sin(),
            if k % 2 == 0 { GREEN } else { [142, 226, 132] },
        );
    }
}

// Waiting

fn question(art: &mut Art, p: f32) {
    art.shadow(21.0, 30.0);
    let mut clawd = Clawd::at(12.0);
    clawd.stretch = 0.03 * wave(p, 2.0, 0.0);
    // The head to one side, and big eyes up to the bubble.
    clawd.lean = 0.9 + 0.7 * wave(p, 1.0, 0.0);
    clawd.look = (0.9, -0.5 + 0.2 * wave(p, 1.0, 0.2));
    clawd.eyes(blink(p, 0.7));
    clawd.left = 45.0 + 24.0 * wave(p, 2.0, 0.0);
    clawd.right = -8.0 + 6.0 * wave(p, 1.0, 0.3);
    clawd.draw(art);

    art.warp = STILL;
    let y = 3.0 + 0.6 * wave(p, 1.0, 0.1);
    art.sprite(
        36.0,
        y,
        &[
            "..kkkkkkkkkkkkkk..",
            ".kwwwwwwwwwwwwwwk.",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwwwwwwwwwwk",
            ".kwwwwwwwwwwwwwwk.",
            "..kwwkkkkkkkkkkk..",
            ".kwwk.............",
            "kkkk..............",
        ],
    );
    art.turned(
        (45.0, y + 6.5),
        &[
            ".rrrr.", "rr..rr", "....rr", "...rr.", "..rr..", "......", "..rr..",
        ],
        (3.0, 3.5),
        12.0 * wave(p, 2.0, 0.0),
    );
}

fn bellhop(art: &mut Art, p: f32) {
    art.shadow(21.0, 30.0);
    let swing = wave(p, 3.0, 0.0);
    let mut clawd = Clawd::at(11.0);
    clawd.stretch = 0.03 * wave(p, 3.0, 0.2);
    clawd.lean = 0.5 * wave(p, 3.0, 0.1);
    clawd.eyes(if p < 0.6 { blink(p, 0.3) } else { Eye::Happy });
    clawd.look = (0.4, 0.0);
    clawd.left = 10.0 * wave(p, 3.0, 0.3);
    clawd.right = 48.0 + 8.0 * swing;
    clawd.draw(art);
    art.sprite(
        13.0,
        TOP - 6.0 + 0.3 * wave(p, 3.0, 0.45),
        &[
            "......yy......",
            "..rrrrrrrrrr..",
            ".Rrrrrrrrrrrr.",
            ".Rrrrrrrrrrrr.",
            ".RyyyyyyyyyyY.",
            "kkkkkkkkkkkkkk",
        ],
    );
    let at = clawd.hand(true);
    let turn = 14.0 + 20.0 * wave(p, 3.0, 0.08);
    // The clapper is late, so it shows on the side the bell leaves.
    art.turned(at, &["yy", "yy"], (1.0 - 1.2 * swing, 10.8), turn);
    art.turned(
        at,
        &[
            "...bb...", "...bb...", "YYYYYYYY", "yyyyyyyY", ".yyyyyY.", ".ywyyyY.", ".ywyyyY.",
            "..yyyY..", "...yy...",
        ]
        .iter()
        .rev()
        .copied()
        .collect::<Vec<_>>(),
        (4.0, 9.0),
        turn,
    );
    art.puff(at.0, at.1, 2.6, ORANGE);
    // Sound waves that open and go away.
    art.warp = STILL;
    for k in 0..3 {
        let a = age(p, k as f32 / 3.0) * 1.5;
        if a < 1.0 {
            let far = 7.0 + 6.0 * a;
            for step in -4..=4 {
                let way = (step as f32 * 7.0 - 12.0).to_radians();
                art.puff(
                    34.5 + way.cos() * far,
                    16.0 + way.sin() * far,
                    1.1 * (1.0 - a * 0.7),
                    DARK,
                );
            }
        }
    }
}

fn fishing(art: &mut Art, p: f32) {
    // The pond on the right.
    art.shadow(20.0, 28.0);
    art.rect(38.0, GROUND - 3.0, 18.0, 1.0, SKY);
    art.rect(36.0, GROUND - 2.0, 22.0, 3.0, SKY);
    art.rect(38.0, GROUND + 1.0, 18.0, 1.0, SKY);
    let glide = 1.5 * wave(p, 1.0, 0.0);
    art.rect(39.0 + glide, GROUND - 1.0, 3.0, 0.75, WHITE);
    art.rect(50.0 - glide, GROUND, 4.0, 0.75, WHITE);

    // Drowsy, until something bites.
    let bite = bump(p, 0.75, 0.45);
    let tug = bite * wave(p, 5.0, 0.0);
    let mut clawd = Clawd::at(9.0);
    clawd.stretch = 0.025 * wave(p, 1.0, 0.0) + 0.04 * bite;
    clawd.lean = -0.9 * bite;
    clawd.look = (0.8, 0.5 - 0.5 * bite);
    clawd.eyes(Eye::Open(if bite > 0.3 {
        1.15
    } else {
        0.45 - 0.35 * bump(p, 0.25, 0.4)
    }));
    clawd.left = 26.0 * bite;
    clawd.right = 2.0 + 12.0 * bite;
    clawd.draw(art);
    art.sprite(
        5.0,
        TOP - 5.0 - 0.9 * bite,
        &[
            ".........cccccccc.........",
            "........ncccccccnn........",
            ".......nnccccccccnn.......",
            ".......RRrrrrrrrrrr.......",
            "..nncccccccccccccccccnnn..",
            "nnnnnnnnnnnnnnnnnnnnnnnnnn",
        ],
    );
    // The rod bends with the bite, and the line follows its tip.
    let at = clawd.hand(true);
    let mut tip = at;
    for k in 0..=28 {
        let t = k as f32 / 28.0;
        tip = (
            at.0 + 15.0 * t,
            at.1 - 11.0 * t + (3.5 * bite + 0.5 * tug) * t * t * t,
        );
        art.puff(tip.0, tip.1, 1.0, WOOD);
    }
    art.puff(at.0, at.1, 2.6, ORANGE);
    let (x, y) = art.pixel(tip.0, tip.1);
    art.warp = STILL;
    let (x, y) = (x / CELL, (y - 1.0) / CELL);
    let float = GROUND - 4.6 + 0.4 * wave(p, 2.0, 0.0) + 1.8 * bite;
    art.rect(x - 0.25, y, 0.5, float - y, GRAY);
    if bite < 0.6 {
        art.rect(x - 1.5, float, 3.0, 1.0, RED);
        art.rect(
            x - 1.5,
            float + 1.0,
            3.0,
            (GROUND - 2.5 - float).clamp(0.0, 1.0),
            WHITE,
        );
    }
    let a = age(p, 0.6) / 0.4;
    if a < 1.0 {
        for k in 0..6 {
            let side = k as f32 - 2.5;
            art.puff(
                x + side * (0.8 + 1.4 * a),
                GROUND - 3.0 - (7.0 - side.abs()) * 2.4 * a * (1.0 - a),
                1.2 * (1.0 - a * 0.6),
                WHITE,
            );
        }
    }
    if bite > 0.25 {
        art.sprite(49.0, TOP - 7.0 - bite, &["rr", "rr", "rr", "..", "rr"]);
    }
}

// Idle

fn sleeping(art: &mut Art, p: f32) {
    for (k, (x, y)) in [
        (13.0, 9.5),
        (17.0, 3.0),
        (53.0, 25.0),
        (5.0, 18.0),
        (56.0, 17.0),
    ]
    .into_iter()
    .enumerate()
    {
        art.sparkle(x, y, 0.45 + 0.35 * wave(p, 1.0, k as f32 / 5.0), CREAM);
    }
    art.sprite(
        4.0,
        3.0,
        &[
            "..cc.", ".cc..", "cc...", "cc...", "ccc..", ".cccc", "..cc.",
        ],
    );
    art.shadow(29.5, 32.0);
    let mut clawd = Clawd::at(20.0);
    clawd.eyes(Eye::Asleep);
    // Deep and slow, nodding a little.
    let breath = wave(p, 1.0, 0.0);
    clawd.stretch = -0.05 + 0.05 * breath;
    clawd.lean = 0.4 * wave(p, 1.0, 0.2);
    clawd.look.1 = 0.5 - 0.3 * breath;
    clawd.left = -32.0 + 5.0 * breath;
    clawd.right = -32.0 + 5.0 * breath;
    clawd.draw(art);
    let y = TOP - 7.0;
    // The pompom is late.
    let hang = 0.7 * wave(p, 1.0, 0.18);
    art.sprite(11.5, y + 6.0 - hang, &[".www.", "wwwww", "wwwwt", ".wtt."]);
    art.sprite(
        12.0,
        y,
        &[
            "...........SSSSSS..........",
            "........SSSSSSSSSSS........",
            "......SSSSwwSSSSSwwS.......",
            ".....BSSSSwwSSSSSwwSSS.....",
            "...BBSSSSSSSSSwwSSSSSSS....",
            "..BBB...BSSSSSwwSSSSSSSS...",
            ".......wwwwwwwwwwwwwwwwwww.",
            ".......tttttttttttttttttt..",
        ],
    );
    art.warp = STILL;
    for k in 0..3 {
        let a = age(p, k as f32 / 3.0);
        let rows: &[&str] = if a < 0.3 {
            &["www", "..w", ".w.", "w..", "www"]
        } else if a < 0.65 {
            &["wwww", "...w", "..w.", ".w..", "wwww"]
        } else {
            &["wwwww", "....w", "...w.", "..w..", ".w...", "wwwww"]
        };
        if (0.04..0.94).contains(&a) {
            art.sprite(
                39.5 + 14.0 * a + 0.6 * (TAU * a).sin(),
                17.0 - 16.0 * a,
                rows,
            );
        }
    }
}

fn party(art: &mut Art, p: f32) {
    // Pairs half a screen apart: in one loop each piece takes the place of the next.
    let colors = [YELLOW, GREEN, PINK, SKY, WHITE, RED];
    for k in 0..26 {
        let n = (k / 2) as f32;
        let x = 2.5 + (n * 17.3) % 55.0;
        let y = (n * 7.7 + 18.0 * (k % 2) as f32 + 18.0 * p) % 36.0 - 1.5;
        let sway = 0.8 * wave(p, 1.0, n * 0.37);
        art.puff(x + sway, y, 1.1, colors[k / 2 % colors.len()]);
    }
    // Two hops per loop: he crouches, flies, and lands softly.
    let q = (p * 2.0).fract();
    let up = toss(q, 0.22, 0.82);
    let crouch = bump(q, 0.12, 0.3) + bump(q, 0.9, 0.24);
    art.shadow(29.5, 26.0 - 7.0 * up);
    let mut clawd = Clawd::at(20.0);
    clawd.eyes(Eye::Happy);
    clawd.hop = 3.4 * up;
    clawd.stretch = 0.05 * up - 0.09 * crouch;
    clawd.lean = 0.9 * wave(p, 1.0, 0.1);
    clawd.look.1 = -0.4 * up;
    clawd.left = -12.0 + 66.0 * up;
    clawd.right = -12.0 + 66.0 * up;
    clawd.draw(art);
    // The hat takes a moment to come down.
    let late = 0.9 * bump(q, 0.8, 0.3);
    art.sprite(
        24.0,
        TOP - 10.0 - late,
        &[
            "....wyw....",
            "....yyy....",
            ".....P.....",
            "....PPP....",
            "....yyP....",
            "...PPyy....",
            "...PPPPP...",
            "..yyPPPPP..",
            "..PPyyyPP..",
            ".PPPPPPyyy.",
        ],
    );
}

fn music(art: &mut Art, p: f32) {
    let side = wave(p, 1.0, 0.0);
    art.shadow(29.5, 26.0);
    let mut clawd = Clawd::at(20.0);
    // Sways with the song and nods twice.
    clawd.lean = 2.2 * side;
    clawd.stretch = 0.04 * wave(p, 2.0, 0.15);
    clawd.eyes(Eye::Happy);
    clawd.look = (0.3 * side - 0.6, 0.0);
    clawd.left = 14.0 * side;
    clawd.right = -14.0 * side;
    clawd.draw(art);
    art.sprite(
        17.0,
        TOP - 4.0,
        &[
            "......kkkkkkkkkkkkkk......",
            "....kkkgggggggggggkkkk....",
            "...kkk..............kkk...",
            "..kkk................kkk..",
            "..kk..................kk..",
            ".kPPk................kPPk.",
            "kPPPPk..............kPPPPk",
            "kPPPPk..............kPPPPk",
            "kPPPPk..............kPPPPk",
            "kPPPPk..............kPPPPk",
            ".kPPk................kPPk.",
        ],
    );
    art.warp = STILL;
    let pink = ["..PP.", "..P.P", "..P.P", "..P..", "PPP..", "PPP.."];
    let blue = ["..BB.", "..B.B", "..B.B", "..B..", "BBB..", "BBB.."];
    for k in 0..4 {
        let a = age(p, k as f32 / 4.0);
        if (0.03..0.9).contains(&a) {
            let x = if k % 2 == 0 {
                9.0 - 3.0 * a
            } else {
                49.0 + 3.0 * a
            };
            art.turned(
                (x + 0.9 * (TAU * a).sin(), 21.0 - 16.0 * a),
                if k < 2 { &pink } else { &blue },
                (2.0, 3.0),
                14.0 * (TAU * a).cos(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_proto::Animation;

    #[test]
    fn scenes_are_full_size_animations() {
        for scene in Scene::ALL {
            let frames = scene.frames();
            assert_eq!(frames.len(), FRAMES, "{scene:?}");
            assert!(frames.iter().all(|f| f.dimensions() == (W, H)));
            assert!(frames.windows(2).any(|w| w[0] != w[1]), "{scene:?}");
        }
    }

    #[test]
    fn scenes_and_files_do_not_repeat() {
        let names: std::collections::HashSet<_> =
            Scene::ALL.iter().map(|s| s.file_name()).collect();
        assert_eq!(names.len(), Scene::ALL.len());
    }

    #[test]
    fn clawd_has_an_orange_body_and_dark_eyes() {
        let mut art = Art {
            img: RgbImage::from_pixel(W, H, Rgb(WHITE)),
            warp: STILL,
        };
        let clawd = Clawd::at(20.0);
        clawd.draw(&mut art);
        let at = |col: f32, row: f32| {
            let (x, y) = art.pixel(clawd.x + col + 0.4, TOP + row + 0.4);
            art.img.get_pixel(x as u32, y as u32).0
        };
        assert_eq!(at(9.0, 4.0), ORANGE);
        assert_eq!(at(0.0, 3.0), SHADE);
        assert_eq!(at(5.0, 5.0), INK);
        assert_eq!(at(14.0, 5.0), INK);
        assert_eq!(at(4.0, 13.0), WHITE, "between the legs");
        // No mouth: below the eyes there is only the body.
        for col in 3..19 {
            assert_eq!(at(col as f32, 9.0), ORANGE);
        }
    }

    /// The last frame leads to the first as any frame leads to the next.
    #[test]
    fn scenes_loop_without_a_jump() {
        let change =
            |a: &RgbImage, b: &RgbImage| a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count();
        for scene in Scene::ALL {
            let f = scene.frames();
            let most = f.windows(2).map(|w| change(&w[0], &w[1])).max().unwrap();
            let seam = change(&f[FRAMES - 1], &f[0]);
            assert!(seam <= most + most / 4, "{scene:?}: {seam} of {most}");
        }
    }

    #[test]
    fn nothing_touches_the_screen_edges() {
        for scene in Scene::ALL {
            let bg = Rgb(scene.background());
            for f in scene.frames() {
                let sides = (0..H).flat_map(|y| [(0, y), (W - 1, y)]);
                let ends = (0..W).flat_map(|x| [(x, 0), (x, H - 1)]);
                for (x, y) in sides.chain(ends) {
                    assert_eq!(*f.get_pixel(x, y), bg, "{scene:?} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn gif_round_trips_through_the_loader() {
        let dir = std::env::temp_dir().join(format!("gmk87-mascot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(Scene::Coding.file_name());
        Scene::Coding.write_gif(&path).unwrap();
        let anim = Animation::load(&path, gmk87_proto::LoadOptions::default()).unwrap();
        assert_eq!(anim.len(), FRAMES);
        assert!(anim.delays_ms().iter().all(|&d| d == u32::from(DELAY_MS)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
