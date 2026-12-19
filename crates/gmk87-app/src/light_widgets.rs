//! Drawn pieces of the "Lights" page: the hue wheel, the lightness bar, the color dots and the
//! effect icons.

use std::f32::consts::TAU;

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind};
use gmk87_proto::lighting::{Rgb, PER_KEY};

use crate::{effects, theme};

/// Diameter of a color dot and the gap between dots.
pub const DOT: f32 = 24.0;
pub const DOT_GAP: f32 = 8.0;

fn to32(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Hue ring with the chosen color in the middle. `hsv` keeps the hue when the color is gray.
/// Returns whether the color changed.
pub fn hue_wheel(ui: &mut egui::Ui, size: f32, color: &mut Rgb, hsv: &mut [f32; 3]) -> bool {
    let before = *color;
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click_and_drag());
    let c = rect.center();
    let outer = size / 2.0 - 1.0;
    let inner = outer * 0.74;

    // Only a press that starts on the ring moves the hue.
    let on_ring = ui
        .input(|i| i.pointer.press_origin())
        .is_some_and(|o| o.distance(c) >= inner * 0.8);
    if let Some(at) = response.interact_pointer_pos().filter(|_| on_ring) {
        let d = at - c;
        hsv[0] = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
        // A gray turns into the picked hue right away.
        if hsv[1] < 0.05 {
            hsv[1] = 1.0;
        }
        if hsv[2] < 0.05 {
            hsv[2] = 1.0;
        }
        *color = hsv_to_rgb(*hsv);
    }

    let p = ui.painter();
    let n = 90;
    let mut mesh = egui::Mesh::default();
    for k in 0..=n {
        let a = TAU * k as f32 / n as f32;
        let dir = vec2(a.cos(), a.sin());
        let col = to32(crate::gradient::hue(a.to_degrees()));
        mesh.colored_vertex(c + dir * inner, col);
        mesh.colored_vertex(c + dir * outer, col);
    }
    for k in 0..n as u32 {
        let i = 2 * k;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    p.add(mesh);
    p.circle_filled(c, inner - 7.0, to32(*color));
    p.circle_stroke(c, inner - 7.0, Stroke::new(1.0, theme::line()));

    let a = hsv[0].to_radians();
    let at = c + vec2(a.cos(), a.sin()) * (inner + outer) / 2.0;
    let r = (outer - inner) / 2.0 + 1.5;
    p.circle_filled(at, r, to32(crate::gradient::hue(hsv[0])));
    p.circle_stroke(at, r, Stroke::new(2.5, Color32::BLACK));
    p.circle_stroke(at, r, Stroke::new(1.5, Color32::WHITE));
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    *color != before
}

/// Bar from black, through the pure hue, to white. Returns whether the color changed.
pub fn lightness_bar(ui: &mut egui::Ui, width: f32, color: &mut Rgb, hsv: &mut [f32; 3]) -> bool {
    let before = *color;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let bar = rect.shrink2(vec2(9.0, 4.0));
    if let Some(at) = response.interact_pointer_pos() {
        set_lightness(hsv, ((at.x - bar.left()) / bar.width()).clamp(0.0, 1.0));
        *color = hsv_to_rgb(*hsv);
    }
    let pure = to32(crate::gradient::hue(hsv[0]));
    let mut mesh = egui::Mesh::default();
    for (f, col) in [(0.0, Color32::BLACK), (0.5, pure), (1.0, Color32::WHITE)] {
        let x = bar.left() + bar.width() * f;
        mesh.colored_vertex(pos2(x, bar.top()), col);
        mesh.colored_vertex(pos2(x, bar.bottom()), col);
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    let p = ui.painter();
    p.add(mesh);
    p.rect_stroke(
        bar,
        3.0,
        Stroke::new(1.0, theme::line()),
        StrokeKind::Outside,
    );
    let at = pos2(bar.left() + bar.width() * lightness(hsv), bar.center().y);
    p.circle_filled(at, 8.0, to32(*color));
    p.circle_stroke(at, 8.0, Stroke::new(2.5, Color32::BLACK));
    p.circle_stroke(at, 8.0, Stroke::new(1.5, Color32::WHITE));
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    *color != before
}

/// Position on the lightness bar: 0 is black, 0.5 the pure hue, 1 white.
fn lightness(hsv: &[f32; 3]) -> f32 {
    if hsv[2] < 0.999 {
        hsv[2] / 2.0
    } else {
        0.5 + (1.0 - hsv[1]) / 2.0
    }
}

fn set_lightness(hsv: &mut [f32; 3], x: f32) {
    if x <= 0.5 {
        (hsv[1], hsv[2]) = (1.0, x * 2.0);
    } else {
        (hsv[1], hsv[2]) = (1.0 - (x - 0.5) * 2.0, 1.0);
    }
}

/// What a color dot shows.
#[derive(Clone, Copy)]
pub enum Dot {
    Color(Rgb),
    Rainbow,
    Add,
}

/// Draws a round color dot (or the "+" one).
pub fn dot(p: &egui::Painter, rect: Rect, dot: Dot, selected: bool, hovered: bool) {
    let c = rect.center();
    let r = rect.width() / 2.0;
    match dot {
        Dot::Color(col) => {
            p.circle_filled(c, r, to32(col));
            // Thin border: white does not vanish on the light card.
            p.circle_stroke(c, r - 0.5, Stroke::new(1.0, theme::line()));
        }
        Dot::Rainbow => {
            let n = 24;
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(c, Color32::WHITE);
            for k in 0..=n {
                let a = TAU * k as f32 / n as f32;
                let col = to32(crate::gradient::hue(a.to_degrees()));
                mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * r, col);
            }
            for k in 1..=n as u32 {
                mesh.add_triangle(0, k, k + 1);
            }
            p.add(mesh);
        }
        Dot::Add => {
            let col = if hovered {
                theme::text()
            } else {
                theme::muted()
            };
            p.circle_stroke(c, r - 1.0, Stroke::new(1.2, col));
            let k = r * 0.4;
            let s = Stroke::new(1.6, col);
            p.line_segment([c - vec2(k, 0.0), c + vec2(k, 0.0)], s);
            p.line_segment([c - vec2(0.0, k), c + vec2(0.0, k)], s);
        }
    }
    if selected || (hovered && !matches!(dot, Dot::Add)) {
        let col = if selected {
            theme::text()
        } else {
            theme::muted()
        };
        p.circle_stroke(c, r + 2.5, Stroke::new(2.0, col));
    }
}

/// Small line icon for each effect, drawn in `rect`.
pub fn effect_icon(p: &egui::Painter, rect: Rect, effect: u8, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0;
    let s = Stroke::new((r * 0.14).max(1.3), color);
    let at = |x: f32, y: f32| c + vec2(x, y) * r;
    let line = |pts: &[(f32, f32)]| {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| at(x, y)).collect();
        p.add(egui::Shape::line(pts, s));
    };
    let wave = |y: f32, amp: f32| {
        let pts: Vec<Pos2> = (0..=16)
            .map(|k| {
                let x = -0.85 + 1.7 * k as f32 / 16.0;
                at(x, y + amp * (x * 3.6).sin())
            })
            .collect();
        p.add(egui::Shape::line(pts, s));
    };
    match effect {
        PER_KEY => {
            for (x, y) in [
                (-0.5, -0.3),
                (0.0, -0.3),
                (0.5, -0.3),
                (-0.25, 0.3),
                (0.25, 0.3),
            ] {
                let key = Rect::from_center_size(at(x, y), vec2(r * 0.38, r * 0.38));
                p.rect_stroke(key, r * 0.08, s, StrokeKind::Middle);
            }
        }
        effects::WAVE => {
            // A wave of three stripes, each one a different color.
            let colors = [
                Color32::from_rgb(255, 80, 80),
                Color32::from_rgb(255, 210, 60),
                Color32::from_rgb(70, 200, 255),
            ];
            for (y, col) in [-0.5, 0.0, 0.5].into_iter().zip(colors) {
                let pts: Vec<Pos2> = (0..=16)
                    .map(|k| {
                        let x = -0.85 + 1.7 * k as f32 / 16.0;
                        at(x, y + 0.14 * (x * 3.6).sin())
                    })
                    .collect();
                p.add(egui::Shape::line(pts, Stroke::new(s.width * 1.3, col)));
            }
        }
        effects::SOLID => {
            let key = Rect::from_center_size(c, vec2(r * 1.3, r * 1.3));
            p.rect_filled(key, r * 0.25, color);
        }
        effects::SOUND => {
            for (i, h) in [0.4, 0.9, 0.6, 0.8, 0.3].into_iter().enumerate() {
                let x = -0.7 + 0.35 * i as f32;
                line(&[(x, -h), (x, h)]);
            }
        }
        // Off.
        0 => {
            p.circle_stroke(c, r * 0.8, s);
            line(&[(-0.56, -0.56), (0.56, 0.56)]);
        }
        // Wave.
        1 => {
            for y in [-0.45, 0.0, 0.45] {
                wave(y, 0.12);
            }
        }
        // Sweep.
        2 => {
            line(&[(-0.5, -0.8), (-0.5, 0.8)]);
            line(&[(-0.2, 0.0), (0.8, 0.0)]);
            line(&[(0.45, -0.32), (0.8, 0.0), (0.45, 0.32)]);
        }
        // Snake.
        3 => line(&[
            (-0.8, -0.6),
            (0.7, -0.6),
            (0.7, 0.0),
            (-0.7, 0.0),
            (-0.7, 0.6),
            (0.8, 0.6),
        ]),
        // Color cycle.
        4 => {
            p.add(egui::Shape::line(
                (0..=20)
                    .map(|k| {
                        let a = -0.3 + 5.2 * k as f32 / 20.0;
                        c + vec2(a.cos(), a.sin()) * r * 0.7
                    })
                    .collect(),
                s,
            ));
            let tip = c + vec2((-0.3f32).cos(), (-0.3f32).sin()) * r * 0.7;
            p.line_segment([tip, tip + vec2(-0.05, -0.45) * r], s);
            p.line_segment([tip, tip + vec2(0.4, -0.15) * r], s);
        }
        // Breathing.
        5 => {
            p.circle_filled(c, r * 0.32, color);
            p.circle_stroke(c, r * 0.8, Stroke::new(s.width, color.gamma_multiply(0.5)));
        }
        // Expand.
        6 => {
            p.circle_filled(c, r * 0.18, color);
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                line(&[(x * 0.42, y * 0.42), (x * 0.88, y * 0.88)]);
            }
        }
        // Trail.
        7 => {
            for (i, x) in [-0.6f32, 0.0, 0.6].into_iter().enumerate() {
                p.circle_filled(at(x, 0.0), r * (0.12 + 0.08 * i as f32), color);
            }
        }
        // Ripple.
        8 => {
            p.circle_filled(c, r * 0.14, color);
            p.circle_stroke(c, r * 0.48, s);
            p.circle_stroke(c, r * 0.86, Stroke::new(s.width, color.gamma_multiply(0.5)));
        }
        // Row.
        9 => {
            let dim = Stroke::new(s.width, color.gamma_multiply(0.4));
            p.line_segment([at(-0.8, -0.55), at(0.8, -0.55)], dim);
            p.line_segment([at(-0.8, 0.55), at(0.8, 0.55)], dim);
            p.line_segment(
                [at(-0.8, 0.0), at(0.8, 0.0)],
                Stroke::new(s.width * 2.0, color),
            );
        }
        // Sparks.
        10 => {
            line(&[(0.0, -0.85), (0.0, 0.85)]);
            line(&[(-0.85, 0.0), (0.85, 0.0)]);
            line(&[(-0.45, -0.45), (0.45, 0.45)]);
            line(&[(-0.45, 0.45), (0.45, -0.45)]);
        }
        // Mosaic.
        11 => {
            for (x, y) in [(-0.4, -0.4), (0.4, -0.4), (-0.4, 0.4), (0.4, 0.4)] {
                let tile = Rect::from_center_size(at(x, y), vec2(r * 0.62, r * 0.62));
                p.rect_stroke(tile, r * 0.08, s, StrokeKind::Middle);
            }
        }
        // Cascade.
        12 => {
            for (x, top, bottom) in [
                (-0.6, -0.8, 0.1),
                (-0.2, -0.4, 0.8),
                (0.2, -0.8, 0.4),
                (0.6, -0.2, 0.8),
            ] {
                line(&[(x, top), (x, bottom)]);
            }
        }
        // Fan.
        13 => {
            for a in [-90.0f32, -45.0, 0.0].map(f32::to_radians) {
                let end = (-0.75 + 1.5 * a.cos(), 0.75 + 1.5 * a.sin());
                line(&[(-0.75, 0.75), end]);
            }
        }
        // Comets.
        14 => {
            p.circle_filled(at(0.45, -0.45), r * 0.26, color);
            line(&[(0.25, -0.25), (-0.8, 0.8)]);
            line(&[(0.05, -0.55), (-0.5, 0.0)]);
        }
        // Stars.
        15 => {
            for (x, y, k) in [(-0.4, -0.4, 0.35), (0.45, -0.1, 0.25), (-0.15, 0.5, 0.25)] {
                line(&[(x - k, y), (x + k, y)]);
                line(&[(x, y - k), (x, y + k)]);
            }
        }
        // Diagonal.
        16 => {
            for d in [-0.7, 0.0, 0.7] {
                line(&[(d - 0.5, 0.8), (d + 0.5, -0.8)]);
            }
        }
        // Pulse.
        17 => line(&[
            (-0.9, 0.0),
            (-0.4, 0.0),
            (-0.2, -0.7),
            (0.1, 0.7),
            (0.3, 0.0),
            (0.9, 0.0),
        ]),
        // Rings and anything else.
        _ => {
            p.circle_stroke(c, r * 0.4, s);
            p.circle_stroke(c, r * 0.82, s);
        }
    }
}

/// Hue (0–360), saturation and value (0–1).
pub fn rgb_to_hsv(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    [h, s, max]
}

pub fn hsv_to_rgb([h, s, v]: [f32; 3]) -> Rgb {
    let pure = crate::gradient::hue(h).map(|c| f32::from(c) / 255.0);
    pure.map(|c| ((1.0 - s + s * c) * v * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips() {
        for c in [
            [255, 0, 0],
            [0, 96, 255],
            [255, 170, 0],
            [255, 255, 255],
            [10, 20, 30],
        ] {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(c)), c);
        }
        assert_eq!(hsv_to_rgb([200.0, 0.0, 1.0]), [255, 255, 255]);
        assert_eq!(hsv_to_rgb([200.0, 1.0, 0.0]), [0, 0, 0]);
    }

    #[test]
    fn lightness_goes_black_pure_white() {
        let mut hsv = [120.0, 1.0, 1.0];
        assert_eq!(lightness(&hsv), 0.5);
        set_lightness(&mut hsv, 0.0);
        assert_eq!(hsv_to_rgb(hsv), [0, 0, 0]);
        set_lightness(&mut hsv, 1.0);
        assert_eq!(hsv_to_rgb(hsv), [255, 255, 255]);
        set_lightness(&mut hsv, 0.25);
        assert!((lightness(&hsv) - 0.25).abs() < 1e-6);
        set_lightness(&mut hsv, 0.75);
        assert!((lightness(&hsv) - 0.75).abs() < 1e-6);
    }
}
