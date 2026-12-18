//! Animations with the Claude Code pixel mascot (M7), drawn in code.
//!
//! The mascot follows the Claude Code design: a rectangular orange body, two tall eyes
//! cut out of the body, a small arm on each side and four little legs. Each "pixel" of the
//! original drawing has the proportions of half a terminal character: 1 wide by 2 tall.
//!
//! - hammering (16 frames, slot 0): two hammer strikes on an anvil, with sparks;
//! - idle (16 frames, slot 1): breathes, blinks and moves its arms, with sparkles around.
//!
//! The mascot belongs to Anthropic: here it is for personal use on the user's own keyboard
//! (their decision).

use std::f32::consts::TAU;

use image::{Rgb, RgbImage};

/// Delay chosen for the scenes (the keyboard uses a single one for both slots).
pub const DELAY_MS: u16 = 100;

const W: u32 = 240;
const H: u32 = 135;

const BG: Rgb<u8> = Rgb([0x1f, 0x1e, 0x1d]);
const ORANGE: Rgb<u8> = Rgb([217, 119, 87]); // #D97757
const EYE: Rgb<u8> = Rgb([0x14, 0x14, 0x13]);
const GROUND: Rgb<u8> = Rgb([0x3a, 0x38, 0x35]);
const SHADOW: [f32; 3] = [0x12 as f32, 0x11 as f32, 0x10 as f32];
const HANDLE: [f32; 3] = [150.0, 98.0, 60.0];
const HEAD: [f32; 3] = [176.0, 174.0, 166.0];
const ANVIL: Rgb<u8> = Rgb([0x4d, 0x4b, 0x48]);
const ANVIL_TOP: Rgb<u8> = Rgb([0x72, 0x6f, 0x6a]);
const HOT: Rgb<u8> = Rgb([232, 124, 72]);
const HOT_BRIGHT: Rgb<u8> = Rgb([255, 196, 120]);
const SPARK: Rgb<u8> = Rgb([255, 222, 140]);
const TWINKLE: Rgb<u8> = Rgb([0xf6, 0xd9, 0x9a]);
const CREAM: Rgb<u8> = Rgb([0xf0, 0xee, 0xe6]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// Working: hammers the anvil.
    Hammering,
    /// Finished or waiting for you: still, but alive.
    Idle,
}

impl Scene {
    pub const ALL: [Scene; 2] = [Scene::Hammering, Scene::Idle];

    pub fn frame_count(self) -> usize {
        16
    }

    /// File name when exporting.
    pub fn file_name(self) -> &'static str {
        match self {
            Scene::Hammering => "claude-martelando.gif",
            Scene::Idle => "claude-parado.gif",
        }
    }

    pub fn frames(self) -> Vec<RgbImage> {
        let n = self.frame_count();
        (0..n).map(|i| self.frame(i, n)).collect()
    }

    fn frame(self, i: usize, n: usize) -> RgbImage {
        let mut img = RgbImage::from_pixel(W, H, BG);
        match self {
            Scene::Hammering => hammering(&mut img, i),
            Scene::Idle => idle(&mut img, i, n),
        }
        img
    }

    /// Writes the scene as an animated GIF (looping), with the [`DELAY_MS`] delay.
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

// Both scenes fit in the keyboard's frames.
const _: () = assert!(16 + 16 <= gmk87_proto::MAX_TOTAL_FRAMES);

// ---------------------------------------------------------------------------------------------
// Basic drawing

/// Filled, half-open rectangle: `[x, x+w) × [y, y+h)`, clipped at the screen edges.
fn rect(img: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, color: Rgb<u8>) {
    for py in y.max(0)..(y + h).min(H as i32) {
        for px in x.max(0)..(x + w).min(W as i32) {
            img.put_pixel(px as u32, py as u32, color);
        }
    }
}

/// Blends `color` over the pixel with coverage `alpha` (0..1).
fn blend(img: &mut RgbImage, x: u32, y: u32, color: [f32; 3], alpha: f32) {
    let p = img.get_pixel_mut(x, y);
    for k in 0..3 {
        p[k] = (p[k] as f32 + (color[k] - p[k] as f32) * alpha).round() as u8;
    }
}

/// Convex polygon with soft edges (4×4 samples per pixel).
fn polygon(img: &mut RgbImage, pts: &[(f32, f32)], color: [f32; 3]) {
    let inside = |x: f32, y: f32| {
        let mut sign = 0.0f32;
        for k in 0..pts.len() {
            let (ax, ay) = pts[k];
            let (bx, by) = pts[(k + 1) % pts.len()];
            let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
            if cross != 0.0 {
                if sign == 0.0 {
                    sign = cross.signum();
                } else if cross.signum() != sign {
                    return false;
                }
            }
        }
        true
    };
    let x0 = pts
        .iter()
        .map(|p| p.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as u32;
    let x1 = pts
        .iter()
        .map(|p| p.0)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(W as f32) as u32;
    let y0 = pts
        .iter()
        .map(|p| p.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as u32;
    let y1 = pts
        .iter()
        .map(|p| p.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(H as f32) as u32;
    const SS: u32 = 4;
    for y in y0..y1 {
        for x in x0..x1 {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    if inside(px, py) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                blend(img, x, y, color, hits as f32 / (SS * SS) as f32);
            }
        }
    }
}

/// Rotated rectangle: center, axis (unit vector), half-width along the axis and half-height.
fn oriented_rect(
    img: &mut RgbImage,
    center: (f32, f32),
    axis: (f32, f32),
    half_along: f32,
    half_across: f32,
    color: [f32; 3],
) {
    let (ax, ay) = (axis.0 * half_along, axis.1 * half_along);
    let (px, py) = (-axis.1 * half_across, axis.0 * half_across);
    let (cx, cy) = center;
    polygon(
        img,
        &[
            (cx - ax - px, cy - ay - py),
            (cx + ax - px, cy + ay - py),
            (cx + ax + px, cy + ay + py),
            (cx - ax + px, cy - ay + py),
        ],
        color,
    );
}

/// Flattened ellipse (shadow on the ground).
fn ellipse(img: &mut RgbImage, cx: f32, cy: f32, rx: f32, ry: f32, color: [f32; 3]) {
    for y in (cy - ry).floor().max(0.0) as u32..(cy + ry).ceil().min(H as f32) as u32 {
        for x in (cx - rx).floor().max(0.0) as u32..(cx + rx).ceil().min(W as f32) as u32 {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let d = dx * dx + dy * dy;
            if d < 1.0 {
                blend(img, x, y, color, (1.0 - d).min(0.5) * 1.6);
            }
        }
    }
}

/// Thick pixel line (sparks).
fn line(img: &mut RgbImage, from: (f32, f32), to: (f32, f32), color: Rgb<u8>) {
    let steps = ((to.0 - from.0).abs().max((to.1 - from.1).abs()).ceil() as i32).max(1);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let x = (from.0 + (to.0 - from.0) * t).round() as i32;
        let y = (from.1 + (to.1 - from.1) * t).round() as i32;
        rect(img, x, y, 2, 2, color);
    }
}

/// 4-point sparkle (`size` 0 = off).
fn twinkle(img: &mut RgbImage, x: i32, y: i32, size: i32) {
    if size == 0 {
        return;
    }
    rect(img, x - size, y, 2 * size + 1, 1, TWINKLE);
    rect(img, x, y - size, 1, 2 * size + 1, TWINKLE);
    rect(img, x - 1, y - 1, 3, 3, CREAM);
}

// ---------------------------------------------------------------------------------------------
// The mascot

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Eyes {
    Open,
    Half,
    Closed,
}

/// Position and pose. The drawing grid has columns of `u` px and rows of `2u` px: body in
/// columns 3..=14 and rows 0..=3, eyes at (5, 1) and (12, 1), arms on row 2 (columns 1–2 and
/// 15–16), legs on row 4 (columns 4, 6, 11 and 13).
#[derive(Debug, Clone, Copy)]
struct Pose {
    /// Top-left corner of the grid (column 0, row 0).
    ox: i32,
    oy: i32,
    u: i32,
    /// Shifts body, eyes and arms (negative = up; the legs stretch down to the ground).
    lift: i32,
    eyes: Eyes,
    left_arm: i32,
    right_arm: i32,
}

impl Pose {
    fn ground(&self) -> i32 {
        self.oy + 10 * self.u
    }

    fn body_top(&self) -> i32 {
        self.oy + self.lift
    }

    /// Tip of the right arm, where the hand holding the hammer sits.
    fn right_hand(&self) -> (f32, f32) {
        let u = self.u as f32;
        (
            (self.ox + 17 * self.u) as f32 - 1.0,
            (self.body_top() + self.right_arm) as f32 + 5.0 * u,
        )
    }

    fn center_x(&self) -> i32 {
        self.ox + 9 * self.u
    }
}

fn mascot(img: &mut RgbImage, p: &Pose) {
    let u = p.u;
    let top = p.body_top();
    // Legs: from the bottom of the body to the ground.
    for col in [4, 6, 11, 13] {
        let y = top + 8 * u;
        rect(img, p.ox + col * u, y, u, p.ground() - y, ORANGE);
    }
    // Body.
    rect(img, p.ox + 3 * u, top, 12 * u, 8 * u, ORANGE);
    // Arms.
    arm(img, p, false);
    arm(img, p, true);
    // Eyes: tall cutouts in the body.
    for col in [5, 12] {
        let x = p.ox + col * u;
        let (y, h) = match p.eyes {
            Eyes::Open => (top + 2 * u, 2 * u),
            Eyes::Half => (top + 3 * u, u),
            Eyes::Closed => (top + 4 * u - (u / 3).max(2), (u / 3).max(2)),
        };
        rect(img, x, y, u, h, EYE);
    }
}

fn arm(img: &mut RgbImage, p: &Pose, right: bool) {
    let u = p.u;
    let (col, dy) = if right {
        (15, p.right_arm)
    } else {
        (1, p.left_arm)
    };
    rect(
        img,
        p.ox + col * u,
        p.body_top() + 4 * u + dy,
        2 * u,
        2 * u,
        ORANGE,
    );
}

// ---------------------------------------------------------------------------------------------
// Hammering

/// One hammer strike in 8 frames: handle angle (degrees; 0 = pointing right, negative =
/// up), how much the body rises and whether it is the impact frame.
const SWING: [(f32, i32, bool); 8] = [
    (-45.0, 0, false),
    (-95.0, -1, false),
    (-122.0, -2, false),
    (-122.0, -2, false),
    (-70.0, 0, false),
    (0.0, 2, true),
    (0.0, 1, false),
    (-18.0, 0, false),
];

const HANDLE_LEN: f32 = 44.0;

fn hammering(img: &mut RgbImage, i: usize) {
    let hit = (i / 8) % 2;
    let (angle, lift, impact) = SWING[i % 8];
    let after = i % 8 == 6;

    let base = Pose {
        ox: 26,
        oy: 64,
        u: 6,
        lift: 0,
        eyes: Eyes::Open,
        left_arm: 0,
        right_arm: 0,
    };
    let ground = base.ground();
    rect(img, 12, ground, 216, 1, GROUND);

    // Anvil, with the glowing workpiece on top. The strike happens with the handle horizontal:
    // the underside of the head touches the workpiece.
    let hand = base.right_hand();
    let strike_x = hand.0 + HANDLE_LEN;
    let piece_top = hand.1 as i32 + 12;
    let ax = strike_x as i32;
    rect(
        img,
        ax - 9,
        piece_top,
        18,
        3,
        if impact || after { HOT_BRIGHT } else { HOT },
    );
    let plate = piece_top + 3;
    rect(img, ax - 22, plate, 44, 5, ANVIL);
    rect(img, ax - 22, plate, 44, 1, ANVIL_TOP);
    // Anvil horn (tapers to the right).
    for k in 0..12 {
        let h = 5 - k * 5 / 12;
        rect(img, ax + 22 + k, plate, 1, h.max(1), ANVIL);
    }
    rect(img, ax - 11, plate + 5, 22, ground - plate - 9, ANVIL);
    rect(img, ax - 18, ground - 4, 36, 4, ANVIL);

    let pose = Pose {
        lift,
        eyes: if impact { Eyes::Closed } else { Eyes::Open },
        right_arm: if angle < -80.0 { -base.u } else { 0 },
        left_arm: if impact { -2 } else { 0 },
        ..base
    };
    mascot(img, &pose);

    // Hammer: handle coming out of the hand and the head set crosswise at the tip.
    let hand = pose.right_hand();
    let (s, c) = angle.to_radians().sin_cos();
    let mid = (
        hand.0 + c * (HANDLE_LEN - 4.0) / 2.0,
        hand.1 + s * (HANDLE_LEN - 4.0) / 2.0,
    );
    oriented_rect(img, mid, (c, s), (HANDLE_LEN + 4.0) / 2.0, 2.5, HANDLE);
    let head = (hand.0 + c * HANDLE_LEN, hand.1 + s * HANDLE_LEN);
    oriented_rect(img, head, (c, s), 7.0, 10.0, HEAD);
    // The hand over the handle.
    arm(img, &pose, true);

    // Sparks on impact and, in the next frame, the ones that flew farther.
    let spark_at = (strike_x, piece_top as f32);
    let turn = if hit == 0 { 0.0 } else { 14.0 };
    if impact {
        for k in 0..6 {
            let a = (-165.0 + k as f32 * 30.0 + turn).to_radians();
            let (s, c) = a.sin_cos();
            line(
                img,
                (spark_at.0 + c * 6.0, spark_at.1 + s * 6.0),
                (spark_at.0 + c * 15.0, spark_at.1 + s * 15.0),
                SPARK,
            );
        }
    } else if after {
        for k in 0..6 {
            let a = (-150.0 + k as f32 * 24.0 + turn).to_radians();
            let (s, c) = a.sin_cos();
            let d = 20.0 + (k % 2) as f32 * 4.0;
            rect(
                img,
                (spark_at.0 + c * d) as i32,
                (spark_at.1 + s * d) as i32,
                2,
                2,
                ORANGE,
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Idle

fn idle(img: &mut RgbImage, i: usize, n: usize) {
    let phase = i as f32 / n as f32;
    // Breathes: rises up to 3 px and comes back.
    let breath = 0.5 - 0.5 * (TAU * phase).cos();
    let lift = -(breath * 3.0).round() as i32;
    let eyes = match i {
        12 => Eyes::Half,
        13 => Eyes::Closed,
        14 => Eyes::Half,
        _ => Eyes::Open,
    };
    // The arms sway a little, one at a time.
    let swing = |offset: f32| -((TAU * (phase + offset)).sin() * 2.0).round() as i32;

    let pose = Pose {
        ox: 48,
        oy: 30,
        u: 8,
        lift,
        eyes,
        left_arm: swing(0.0),
        right_arm: swing(0.5),
    };
    // Shadow on the ground: shrinks when the body rises.
    let ground = pose.ground() as f32;
    ellipse(
        img,
        pose.center_x() as f32,
        ground + 2.0,
        62.0 - breath * 6.0,
        4.0,
        SHADOW,
    );
    mascot(img, &pose);

    // Sparkles around, taking turns.
    const SPOTS: [(i32, i32); 4] = [(28, 34), (206, 26), (218, 84), (22, 92)];
    for (k, &(x, y)) in SPOTS.iter().enumerate() {
        let size = match (i + k * 4) % n {
            0 | 4 => 1,
            1 | 3 => 3,
            2 => 5,
            _ => 0,
        };
        twinkle(img, x, y, size);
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
            assert_eq!(frames.len(), scene.frame_count(), "{scene:?}");
            assert!(frames.iter().all(|f| f.dimensions() == (W, H)));
            assert!(frames.windows(2).any(|w| w[0] != w[1]), "{scene:?}");
        }
    }

    #[test]
    fn scenes_loop_without_a_jump() {
        // The "after the last" frame is identical to the first.
        for scene in Scene::ALL {
            let n = scene.frame_count();
            assert_eq!(scene.frame(n, n), scene.frame(0, n), "{scene:?}");
        }
    }

    #[test]
    fn mascot_has_orange_body_and_dark_eyes() {
        let p = Pose {
            ox: 48,
            oy: 30,
            u: 8,
            lift: 0,
            eyes: Eyes::Open,
            left_arm: 0,
            right_arm: 0,
        };
        let mut img = RgbImage::from_pixel(W, H, BG);
        mascot(&mut img, &p);
        let at = |col: i32, row: f32| {
            *img.get_pixel(
                (p.ox + col * p.u + p.u / 2) as u32,
                (p.oy as f32 + row * 2.0 * p.u as f32 + p.u as f32) as u32,
            )
        };
        assert_eq!(at(9, 0.0), ORANGE); // body
        assert_eq!(at(5, 1.0), EYE); // left eye
        assert_eq!(at(12, 1.0), EYE); // right eye
        assert_eq!(at(1, 2.0), ORANGE); // arm
        assert_eq!(at(4, 4.0), ORANGE); // leg
        assert_eq!(at(5, 4.0), BG); // between the legs
        assert_eq!(at(1, 1.0), BG); // above the arm
    }

    #[test]
    fn nothing_touches_the_screen_edges() {
        for scene in Scene::ALL {
            for f in scene.frames() {
                for x in 0..W {
                    assert_eq!(*f.get_pixel(x, 0), BG, "{scene:?}");
                    assert_eq!(*f.get_pixel(x, H - 1), BG, "{scene:?}");
                }
                for y in 0..H {
                    assert_eq!(*f.get_pixel(0, y), BG, "{scene:?}");
                    assert_eq!(*f.get_pixel(W - 1, y), BG, "{scene:?}");
                }
            }
        }
    }

    #[test]
    fn gif_round_trips_through_the_loader() {
        let dir = std::env::temp_dir().join(format!("gmk87-mascot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(Scene::Idle.file_name());
        Scene::Idle.write_gif(&path).unwrap();
        let anim = Animation::load(&path, gmk87_proto::LoadOptions::default()).unwrap();
        assert_eq!(anim.len(), 16);
        assert!(anim.delays_ms().iter().all(|&d| d == u32::from(DELAY_MS)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
