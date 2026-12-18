//! Relógios desenhados pelo app.
//!
//! Este app não muda o relógio do teclado (docs/PESQUISA_HARDWARE.md), e regravar imagens a cada minuto gastaria a
//! memória dele. Então o app grava as 12 horas de uma vez (um quadro a cada 10 a 60 minutos)
//! e depois só escolhe qual quadro aparece. A hora mostrada é aproximada.

use gmk87_proto::Animation;
use image::{imageops, Rgb, RgbImage};

use crate::font::{draw_text, text_width, GLYPH_H};
use crate::i18n::t;
use crate::status::{HEIGHT, WIDTH};

/// Desenha ampliado e reduz, para suavizar as bordas.
const SS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockStyle {
    Dark,
    Light,
    Words,
    Ring,
}

impl ClockStyle {
    pub const ALL: [Self; 4] = [Self::Dark, Self::Light, Self::Words, Self::Ring];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => t("Ponteiro escuro"),
            Self::Light => t("Ponteiro claro"),
            Self::Words => t("Por extenso"),
            Self::Ring => t("Anel"),
        }
    }

    /// As 12 horas em `steps` quadros (divisor de 720).
    pub fn animation(self, steps: u8) -> Animation {
        let base = self.base();
        let frames: Vec<RgbImage> = (0..steps).map(|i| self.draw(&base, i, steps)).collect();
        let n = frames.len();
        Animation::from_frames(frames, vec![1000; n]).expect("quadros em 240×135")
    }

    pub fn frame(self, step: u8, steps: u8) -> RgbImage {
        self.draw(&self.base(), step, steps)
    }

    /// A parte que não muda com a hora.
    fn base(self) -> RgbImage {
        match self {
            Self::Dark => dial([16, 18, 26], [120, 126, 145]),
            Self::Light => dial([238, 234, 224], [120, 112, 100]),
            Self::Words => RgbImage::from_pixel(WIDTH, HEIGHT, Rgb([20, 24, 44])),
            Self::Ring => canvas([10, 14, 16]),
        }
    }

    fn draw(self, base: &RgbImage, step: u8, steps: u8) -> RgbImage {
        let minutes = u32::from(step) * 720 / u32::from(steps);
        let turn = minutes as f32 / 720.0;
        let img = base.clone();
        match self {
            Self::Dark => hand(img, turn, [255, 150, 70]),
            Self::Light => hand(img, turn, [200, 50, 45]),
            Self::Words => words(img, minutes),
            Self::Ring => ring(img, minutes, turn),
        }
    }
}

fn canvas(bg: [u8; 3]) -> RgbImage {
    RgbImage::from_pixel(WIDTH * SS, HEIGHT * SS, Rgb(bg))
}

fn finish(img: RgbImage) -> RgbImage {
    imageops::resize(&img, WIDTH, HEIGHT, imageops::FilterType::Triangle)
}

/// Pinta os pixels em que `inside(dx, dy)` vale, com a origem no centro e em pixels da tela.
fn paint(img: &mut RgbImage, color: [u8; 3], inside: impl Fn(f32, f32) -> bool) {
    let (cx, cy) = (WIDTH as f32 / 2.0, HEIGHT as f32 / 2.0);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let dx = (x as f32 + 0.5) / SS as f32 - cx;
        let dy = (y as f32 + 0.5) / SS as f32 - cy;
        if inside(dx, dy) {
            *p = Rgb(color);
        }
    }
}

/// Traço reto do raio `from` ao `to`, na direção `turn` (0 = topo, sentido horário).
fn spoke(img: &mut RgbImage, color: [u8; 3], turn: f32, from: f32, to: f32, half_width: f32) {
    let (s, c) = (turn * std::f32::consts::TAU).sin_cos();
    paint(img, color, |dx, dy| {
        let along = dx * s - dy * c;
        let across = dx * c + dy * s;
        along >= from && along <= to && across.abs() <= half_width
    });
}

/// Mostrador sem ponteiro.
fn dial(bg: [u8; 3], marks: [u8; 3]) -> RgbImage {
    let mut img = canvas(bg);
    for i in 0..24 {
        let (from, width) = if i % 6 == 0 {
            (48.0, 2.5)
        } else if i % 2 == 0 {
            (53.0, 1.5)
        } else {
            (58.0, 0.7)
        };
        spoke(&mut img, marks, i as f32 / 24.0, from, 62.0, width);
    }
    img
}

/// Um ponteiro só, o das horas.
fn hand(mut img: RgbImage, turn: f32, color: [u8; 3]) -> RgbImage {
    spoke(&mut img, color, turn, -10.0, 50.0, 2.5);
    paint(&mut img, color, |dx, dy| dx.hypot(dy) <= 6.0);
    finish(img)
}

fn centered(img: &mut RgbImage, y: u32, text: &str, scale: u32, color: [u8; 3]) {
    let x = (WIDTH.saturating_sub(text_width(text, scale))) / 2;
    draw_text(img, x as i32, y as i32, text, scale, Rgb(color));
}

fn words(mut img: RgbImage, minutes: u32) -> RgbImage {
    const HOURS: [&str; 12] = [
        "DOZE", "UMA", "DUAS", "TRES", "QUATRO", "CINCO", "SEIS", "SETE", "OITO", "NOVE", "DEZ",
        "ONZE",
    ];
    let hour = (minutes / 60 % 12) as usize;
    let tail = match (minutes % 60, hour) {
        (0, 1) => "HORA",
        (0, _) => "HORAS",
        (10, _) => "E DEZ",
        (15, _) => "E QUINZE",
        (20, _) => "E VINTE",
        (30, _) => "E MEIA",
        (40, _) => "E QUARENTA",
        (45, _) => "E QUARENTA E CINCO",
        (50, _) => "E CINQUENTA",
        _ => "E POUCO",
    };
    let scale = (2..=4)
        .rev()
        .find(|s| text_width(tail, *s) <= WIDTH - 8)
        .unwrap_or(2);
    centered(&mut img, 26, HOURS[hour], 6, [250, 240, 215]);
    centered(&mut img, 84, tail, scale, [120, 170, 240]);
    img
}

fn ring(mut img: RgbImage, minutes: u32, turn: f32) -> RgbImage {
    let in_ring = |dx: f32, dy: f32| (50.0..=62.0).contains(&dx.hypot(dy));
    paint(&mut img, [34, 44, 48], in_ring);
    paint(&mut img, [60, 205, 170], |dx, dy| {
        let angle = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
        in_ring(dx, dy) && angle <= turn
    });
    let mut img = finish(img);
    let hour = match minutes / 60 % 12 {
        0 => 12,
        h => h,
    };
    let text = format!("{hour}:{:02}", minutes % 60);
    let y = (HEIGHT - GLYPH_H * 3) / 2;
    centered(&mut img, y, &text, 3, [235, 240, 240]);
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_is_different() {
        for style in ClockStyle::ALL {
            let a = style.animation(48);
            assert_eq!(a.len(), 48);
            for (i, f) in a.frames().iter().enumerate() {
                assert!(a.frames()[..i].iter().all(|g| g != f), "{style:?} {i}");
            }
        }
    }

    #[test]
    fn hand_points_to_three_o_clock() {
        let f = ClockStyle::Dark.frame(6, 24);
        assert_eq!(f.get_pixel(150, 67).0, [255, 150, 70]);
        assert_ne!(f.get_pixel(90, 67).0, [255, 150, 70]);
    }
}
