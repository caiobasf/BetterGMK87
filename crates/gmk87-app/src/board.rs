//! The drawn keyboard, styled after the real GMK87: a case with a wide border, keys in recessed
//! wells per group, the screen and rotary knob on a single aluminium plate, and the side LED
//! below Page Down. Measurements taken from photos (1u ≈ 95 px). Black or white.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind,
    TextureHandle, Vec2,
};
use gmk87_proto::lighting::LEDS;
use serde::{Deserialize, Serialize};

use crate::theme;

/// A drawn key. `position` is the firmware's (15 per row).
pub struct Key {
    pub position: u8,
    pub led: Option<u8>,
    x: f32,
    y: f32,
    w: f32,
}

impl Key {
    /// Key center, in key units from the top-left corner.
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + 0.5)
    }
}

/// Color of the drawn keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BoardColor {
    #[default]
    Black,
    White,
}

/// Colors of each part of the keyboard.
struct Palette {
    case: Color32,
    case_edge: Color32,
    shine: Color32,
    well: Color32,
    cap_side: Color32,
    cap_top: Color32,
    cap_hover: Color32,
    legend: Color32,
    /// How much the light tints the key (on white, the key is already light).
    tint: f32,
    knob: Color32,
    knob_face: Color32,
    knob_mark: Color32,
}

impl BoardColor {
    fn palette(self) -> Palette {
        match self {
            Self::Black => Palette {
                case: Color32::from_rgb(24, 24, 27),
                case_edge: Color32::from_rgb(50, 50, 55),
                shine: Color32::from_rgb(64, 64, 68),
                well: Color32::from_rgb(10, 10, 12),
                cap_side: Color32::from_rgb(38, 39, 44),
                cap_top: Color32::from_rgb(58, 60, 66),
                cap_hover: Color32::from_rgb(72, 74, 81),
                legend: Color32::from_rgb(236, 237, 240),
                tint: 1.0,
                knob: Color32::from_rgb(20, 20, 22),
                knob_face: Color32::from_rgb(34, 34, 37),
                knob_mark: Color32::from_rgb(220, 220, 224),
            },
            Self::White => Palette {
                case: Color32::from_rgb(232, 231, 226),
                case_edge: Color32::from_rgb(204, 203, 197),
                shine: Color32::from_rgb(250, 250, 248),
                well: Color32::from_rgb(178, 178, 174),
                cap_side: Color32::from_rgb(212, 212, 207),
                cap_top: Color32::from_rgb(246, 246, 243),
                cap_hover: Color32::from_rgb(234, 234, 230),
                legend: Color32::from_rgb(62, 64, 72),
                tint: 0.6,
                knob: Color32::from_rgb(168, 170, 174),
                knob_face: Color32::from_rgb(196, 198, 201),
                knob_mark: Color32::from_rgb(70, 72, 78),
            },
        }
    }
}

/// Rotary knob (its press function).
pub const KNOB: u8 = 14;
/// Fn: the computer never receives this key.
pub const FN: u8 = 85;
/// Width and height of the keyboard, in key units.
pub const WIDTH_KEYS: f32 = SIZE.x;
pub const HEIGHT_KEYS: f32 = SIZE.y;
/// Size in key units, without the case.
const SIZE: Vec2 = vec2(18.25, 6.25);
/// Case border: sides, top and bottom.
const SIDE: f32 = 0.42;
const TOP: f32 = 0.72;
const BOTTOM: f32 = 0.5;
/// Recessed wells where the keys sit: (x, y, width, height).
const WELLS: [(f32, f32, f32, f32); 9] = [
    (0.0, 0.0, 1.0, 1.0),
    (1.25, 0.0, 4.0, 1.0),
    (5.5, 0.0, 4.0, 1.0),
    (9.75, 0.0, 4.0, 1.0),
    (14.0, 0.0, 1.0, 1.0),
    (0.0, 1.25, 15.0, 5.0),
    (15.25, 1.25, 3.0, 2.0),
    (16.25, 4.25, 1.0, 1.0),
    (15.25, 5.25, 3.0, 1.0),
];
/// Aluminium plate holding the screen and the knob.
const PLATE: (f32, f32, f32, f32) = (15.25, 0.0, 3.0, 1.0);
/// Gray aluminium, only slightly silvery.
const ALU_LIGHT: Color32 = Color32::from_rgb(138, 140, 144);
const ALU_DARK: Color32 = Color32::from_rgb(104, 106, 110);
const ALU_EDGE: Color32 = Color32::from_rgb(84, 86, 90);
const SIDE_LED_OFF: Color32 = Color32::from_rgb(104, 110, 118);
/// How far a key sinks when pressed, in key units, and how long it takes.
const PRESS_DEPTH: f32 = 0.09;
const PRESS_TIME: f32 = 0.07;

/// Position, LED and width of each key, one row at a time.
pub fn keys() -> &'static [Key] {
    static KEYS: std::sync::OnceLock<Vec<Key>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| {
        let mut out = Vec::new();
        // (x, y, width, first position, first LED, count)
        let mut run = |x: f32, y: f32, w: f32, position: u8, led: u8, n: u8| {
            for i in 0..n {
                out.push(Key {
                    position: position + i,
                    led: Some(led + i),
                    x: x + w * f32::from(i),
                    y,
                    w,
                });
            }
        };
        run(0.0, 0.0, 1.0, 0, 0, 1);
        run(1.25, 0.0, 1.0, 1, 1, 4);
        run(5.5, 0.0, 1.0, 5, 5, 4);
        run(9.75, 0.0, 1.0, 9, 9, 4);
        run(14.0, 0.0, 1.0, 13, 13, 1);

        run(0.0, 1.25, 1.0, 15, 14, 13);
        run(13.0, 1.25, 2.0, 28, 27, 1);
        run(15.25, 1.25, 1.0, 29, 28, 1);
        run(16.25, 1.25, 1.0, 79, 29, 1);
        run(17.25, 1.25, 1.0, 59, 30, 1);

        run(0.0, 2.25, 1.5, 30, 31, 1);
        run(1.5, 2.25, 1.0, 31, 32, 12);
        run(13.5, 2.25, 1.5, 43, 44, 1);
        run(15.25, 2.25, 1.0, 44, 45, 1);
        run(16.25, 2.25, 1.0, 80, 46, 2);

        run(0.0, 3.25, 1.75, 45, 48, 1);
        run(1.75, 3.25, 1.0, 46, 49, 11);
        run(12.75, 3.25, 2.25, 58, 60, 1);

        run(0.0, 4.25, 2.25, 60, 61, 1);
        run(2.25, 4.25, 1.0, 62, 62, 10);
        run(12.25, 4.25, 2.75, 73, 72, 1);
        run(16.25, 4.25, 1.0, 74, 73, 1);

        run(0.0, 5.25, 1.25, 75, 74, 3);
        run(3.75, 5.25, 6.25, 83, 77, 1);
        run(10.0, 5.25, 1.25, 84, 78, 4);
        run(15.25, 5.25, 1.0, 88, 82, 2);
        run(17.25, 5.25, 1.0, 82, 84, 1);
        out
    })
}

pub struct View<'a> {
    pub lights: &'a [Color32; LEDS],
    pub labels: &'a dyn Fn(u8) -> String,
    /// Positions marked with an outline.
    pub selected: Option<u8>,
    /// The selected key is the one being remapped: it is also darkened, since it cannot be its
    /// own new function.
    pub locked: bool,
    /// Positions with a dot (remapped function).
    pub changed: &'a dyn Fn(u8) -> bool,
    /// Keys currently pressed on the real keyboard (they sink in the drawing).
    pub held: &'a dyn Fn(u8) -> bool,
    pub screen: Option<&'a TextureHandle>,
    /// What to draw when there is no image: the stock clock's time.
    pub clock: String,
    /// Side LED color, below Page Down (`None`: off and not clickable).
    pub side: Option<Color32>,
    pub color: BoardColor,
    /// How far the rotary knob has turned, in radians.
    pub knob_turn: f32,
}

#[derive(Default)]
pub struct Touch {
    /// The side LED was clicked.
    pub side: bool,
    /// Key clicked right now.
    pub clicked: Option<u8>,
    /// Key under the cursor with the button held (for paint-dragging).
    pub pressed: Option<u8>,
    pub screen: bool,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// How visible the light is, by its strongest channel.
fn level(c: Color32) -> f32 {
    f32::from(c.r().max(c.g()).max(c.b())) / 255.0
}

/// Total size in key units, including the case.
fn total() -> Vec2 {
    vec2(SIZE.x + 2.0 * SIDE, SIZE.y + TOP + BOTTOM)
}

pub fn height_for(width: f32) -> f32 {
    width / total().x * total().y
}

/// Rectangle with a top-to-bottom gradient (no rounded corners).
fn vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

pub fn show(ui: &mut egui::Ui, width: f32, view: &View<'_>) -> Touch {
    let pal = view.color.palette();
    let unit = width / total().x;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, height_for(width)), Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(24.0));
    let radius = |r: f32| CornerRadius::same((r * unit).round().clamp(1.0, 60.0) as u8);
    let origin = rect.min + vec2(SIDE, TOP) * unit;
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(origin + vec2(x, y) * unit, vec2(w, h) * unit)
    };

    // Case: floor shadow, matte body and a thin highlight on the top edge.
    let floor = Shadow {
        offset: [0, (0.12 * unit) as i8],
        blur: (0.5 * unit) as u8,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    painter.add(floor.as_shape(rect, radius(0.14)));
    painter.rect_filled(rect, radius(0.14), pal.case);
    painter.rect_stroke(
        rect.shrink(0.5),
        radius(0.14),
        Stroke::new(1.0, pal.case_edge),
        StrokeKind::Inside,
    );
    let shine = Rect::from_min_size(
        rect.min + vec2(0.2 * unit, 1.0),
        vec2(rect.width() - 0.4 * unit, 1.0),
    );
    painter.rect_filled(shine, 0.0, pal.shine);

    // Key wells (slightly larger than the keys).
    let pad = 0.05;
    for (x, y, w, h) in WELLS {
        let well = at(x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad);
        painter.rect_filled(well, radius(0.08), pal.well);
    }

    let pointer = response.hover_pos().or(response.interact_pointer_pos());
    let down = ui.input(|i| i.pointer.primary_down()) && response.is_pointer_button_down_on();
    let mut touch = Touch::default();
    let gap = 0.045 * unit;

    // Light bleeds around the keys: first all the lights, then the keys on top.
    for key in keys() {
        let light = key
            .led
            .map_or(Color32::BLACK, |l| view.lights[usize::from(l)]);
        let l = level(light);
        if l > 0.02 {
            let cap = at(key.x, key.y, key.w, 1.0).shrink(gap);
            let glow = Shadow {
                offset: [0, 0],
                blur: (0.3 * unit) as u8,
                spread: (0.05 * unit) as u8,
                color: light.gamma_multiply(0.8 * l.sqrt()),
            };
            painter.add(glow.as_shape(cap, radius(0.16)));
        }
    }
    let mut hovered = None;
    for key in keys() {
        let rest = at(key.x, key.y, key.w, 1.0).shrink(gap);
        let light = key
            .led
            .map_or(Color32::BLACK, |l| view.lights[usize::from(l)]);
        let l = level(light) * pal.tint;
        let over = pointer.is_some_and(|p| rest.contains(p));
        if over {
            hovered = Some(key.position);
        }
        let held = (view.held)(key.position);
        // Sinks and returns smoothly, at the pace of a real key.
        let id = response.id.with(("tecla", key.position));
        let t = ui
            .ctx()
            .animate_bool_with_time(id, held || (over && down), PRESS_TIME);
        let cap = rest.translate(vec2(0.0, PRESS_DEPTH * unit * t));
        // Shadow under the key: it fades as the key sinks.
        let lift = Shadow {
            offset: [0, ((0.06 * (1.0 - t)) * unit) as i8],
            blur: (0.08 * unit) as u8,
            spread: 0,
            color: Color32::from_black_alpha((120.0 * (1.0 - t)) as u8),
        };
        painter.add(lift.as_shape(rest, radius(0.16)));
        let darken = |c: Color32| mix(c, Color32::BLACK, 0.14 * t);
        let top_color = if over { pal.cap_hover } else { pal.cap_top };
        painter.rect_filled(cap, radius(0.16), darken(mix(pal.cap_side, light, 0.3 * l)));
        // Soft top surface: slightly smaller, pulled upward.
        let top = Rect::from_min_max(
            cap.min + vec2(0.07 * unit, 0.05 * unit),
            cap.max - vec2(0.07 * unit, 0.11 * unit),
        );
        let face = darken(mix(top_color, light, 0.12 * l));
        painter.rect_filled(top, radius(0.13), face);
        // Soft gloss on the upper half of the surface.
        let gloss = Rect::from_min_max(top.min, pos2(top.right(), top.center().y));
        painter.rect_filled(
            gloss.shrink2(vec2(0.04 * unit, 0.02 * unit)),
            radius(0.1),
            Color32::from_white_alpha(if view.color == BoardColor::White {
                10
            } else {
                6
            }),
        );
        let color = mix(pal.legend, light, 0.5 * l);
        legend_text(&painter, top, unit, &(view.labels)(key.position), color);
        if (view.changed)(key.position) {
            let dot = top.right_top() + vec2(-0.12, 0.12) * unit;
            painter.circle_filled(dot, 0.055 * unit, theme::accent());
        }
        if view.selected == Some(key.position) {
            if view.locked {
                painter.rect_filled(cap, radius(0.16), Color32::from_black_alpha(150));
            }
            painter.rect_stroke(
                cap,
                radius(0.16),
                Stroke::new(2.0, theme::accent()),
                StrokeKind::Outside,
            );
        }
    }

    // Side LED: the gray pill below Page Down.
    let mut side_over = false;
    let bar = at(17.33, 3.46, 0.92, 0.18);
    let pill = CornerRadius::same((bar.height() / 2.0) as u8);
    match view.side {
        Some(light) if level(light) > 0.02 => {
            let l = level(light);
            let glow = Shadow {
                offset: [0, 0],
                blur: (0.4 * unit) as u8,
                spread: (0.05 * unit) as u8,
                color: light.gamma_multiply(0.85 * l.sqrt()),
            };
            painter.add(glow.as_shape(bar, pill));
            painter.rect_filled(bar, pill, mix(SIDE_LED_OFF, light, l.sqrt()));
        }
        _ => {
            painter.rect_filled(bar, pill, SIDE_LED_OFF);
        }
    }
    if view.side.is_some() {
        side_over = pointer.is_some_and(|p| bar.expand(0.15 * unit).contains(p));
        if side_over {
            painter.rect_stroke(
                bar.expand(2.0),
                pill,
                Stroke::new(1.5, theme::accent()),
                StrokeKind::Outside,
            );
        }
    }

    // Gray aluminium plate, lightly brushed, with the screen and the knob.
    let (px, py, pw, ph) = PLATE;
    let plate = at(px - pad, py - pad, pw + 2.0 * pad, ph + 2.0 * pad);
    {
        let clip = painter.with_clip_rect(plate.shrink(1.0));
        vertical_gradient(&clip, plate, ALU_LIGHT, ALU_DARK);
        let mut y = plate.top();
        let mut seed = 12_345u32;
        while y < plate.bottom() {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let shade = if (seed >> 16).is_multiple_of(2) {
                Color32::from_white_alpha(8)
            } else {
                Color32::from_black_alpha(8)
            };
            clip.line_segment(
                [pos2(plate.left(), y), pos2(plate.right(), y)],
                Stroke::new(1.0, shade),
            );
            y += 2.0;
        }
    }
    painter.rect_stroke(
        plate,
        radius(0.08),
        Stroke::new(1.0, ALU_EDGE),
        StrokeKind::Inside,
    );

    // 240×135 screen, with its black bezel.
    let window = at(15.45, 0.07, 1.6, 0.86);
    painter.rect_filled(
        window.expand(0.03 * unit),
        radius(0.04),
        Color32::from_rgb(10, 10, 11),
    );
    let h = window.height();
    let lcd = Rect::from_center_size(window.center(), vec2(h * 240.0 / 135.0, h));
    if let Some(texture) = view.screen {
        egui::Image::new(texture).paint_at(ui, lcd);
    } else {
        painter.rect_filled(lcd, 0.0, Color32::from_rgb(0, 117, 148));
        painter.text(
            lcd.center(),
            Align2::CENTER_CENTER,
            &view.clock,
            theme::legend(0.42 * unit),
            Color32::from_rgb(198, 255, 247),
        );
    }
    let screen_over = pointer.is_some_and(|p| window.contains(p));
    if screen_over {
        painter.rect_stroke(
            window.expand(0.03 * unit),
            radius(0.04),
            Stroke::new(2.0, theme::accent()),
            StrokeKind::Outside,
        );
    }

    // Rotary knob: knurled, with a highlight on top and the mark that turns with it.
    let c = origin + vec2(17.8, 0.5) * unit;
    let r = 0.4 * unit;
    let over = pointer.is_some_and(|p| p.distance(c) < r);
    if over {
        hovered = Some(KNOB);
    }
    let knob_id = response.id.with("botao");
    let pushed =
        ui.ctx()
            .animate_bool_with_time(knob_id, (view.held)(KNOB) || (over && down), PRESS_TIME);
    let shadow = Shadow {
        offset: [0, (0.05 * unit) as i8],
        blur: (0.12 * unit) as u8,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    painter.add(shadow.as_shape(
        Rect::from_center_size(c, Vec2::splat(2.0 * r)),
        CornerRadius::same(r as u8),
    ));
    let rk = r * (1.0 - 0.05 * pushed);
    painter.circle_filled(c, rk, pal.knob);
    for k in 0..48 {
        let a = view.knob_turn + std::f32::consts::TAU * k as f32 / 48.0;
        let d = vec2(a.cos(), a.sin());
        painter.line_segment(
            [c + d * rk * 0.88, c + d * rk],
            Stroke::new(1.0, mix(pal.knob, Color32::WHITE, 0.18)),
        );
    }
    let face = mix(pal.knob_face, Color32::WHITE, if over { 0.08 } else { 0.0 });
    painter.circle_filled(c, rk * 0.82, mix(face, Color32::BLACK, 0.15 * pushed));
    for (f, a) in [(0.68, 10), (0.5, 8), (0.32, 6)] {
        painter.circle_stroke(c, rk * f, Stroke::new(1.0, Color32::from_white_alpha(a)));
    }
    painter.circle_filled(
        c + vec2(-0.32, -0.36) * rk,
        rk * 0.22,
        Color32::from_white_alpha(26),
    );
    // The mark: a stroke from the center to the edge, at the knob's angle (pointing up at rest).
    let mark = view.knob_turn - std::f32::consts::FRAC_PI_2;
    let d = vec2(mark.cos(), mark.sin());
    painter.line_segment(
        [c + d * rk * 0.45, c + d * rk * 0.74],
        Stroke::new((0.035 * unit).max(1.5), pal.knob_mark),
    );
    painter.circle_stroke(c, rk, Stroke::new(1.0, mix(pal.knob, Color32::WHITE, 0.3)));
    if view.selected == Some(KNOB) {
        if view.locked {
            painter.circle_filled(c, r, Color32::from_black_alpha(150));
        }
        painter.circle_stroke(c, r + 2.0, Stroke::new(2.0, theme::accent()));
    }
    if (view.changed)(KNOB) {
        painter.circle_filled(c + vec2(r, -r) * 0.7, 0.055 * unit, theme::accent());
    }

    if hovered.is_some() || screen_over || side_over {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if down {
        touch.pressed = hovered;
    }
    if response.clicked() {
        touch.clicked = hovered;
        touch.screen = screen_over;
        touch.side = side_over;
    }
    touch
}

/// Upper symbol on number and punctuation keys, as on real keycaps.
fn shifted(text: &str) -> Option<&'static str> {
    Some(match text {
        "`" => "~",
        "1" => "!",
        "2" => "@",
        "3" => "#",
        "4" => "$",
        "5" => "%",
        "6" => "^",
        "7" => "&",
        "8" => "*",
        "9" => "(",
        "0" => ")",
        "-" => "_",
        "=" => "+",
        "[" => "{",
        "]" => "}",
        "\\" => "|",
        ";" => ":",
        "'" => "\"",
        "," => "<",
        "." => ">",
        "/" => "?",
        _ => return None,
    })
}

/// The key legend, styled like real keycaps: paired symbols, arrows and drawn icons.
fn legend_text(painter: &egui::Painter, top: Rect, unit: f32, text: &str, color: Color32) {
    let c = top.center();
    let stroke = Stroke::new((0.035 * unit).max(1.2), color);
    match text {
        "" => {
            // Space bar: the small dash at the top.
            let y = top.top() + 0.16 * unit;
            painter.line_segment(
                [pos2(c.x - 0.3 * unit, y), pos2(c.x + 0.3 * unit, y)],
                stroke,
            );
        }
        "←" | "→" | "↑" | "↓" => arrow(painter, c, 0.15 * unit, text, color),
        "Backspace" => {
            // Long left arrow.
            let (a, b) = (c - vec2(0.3 * unit, 0.0), c + vec2(0.3 * unit, 0.0));
            painter.line_segment([a, b], stroke);
            painter.line_segment([a, a + vec2(0.1, -0.07) * unit], stroke);
            painter.line_segment([a, a + vec2(0.1, 0.07) * unit], stroke);
        }
        "Enter" => {
            let font = theme::legend(0.22 * unit);
            painter.text(
                c + vec2(0.1 * unit, 0.0),
                Align2::CENTER_CENTER,
                "Enter",
                font,
                color,
            );
            // Return arrow before the word.
            let tip = c + vec2(-0.48 * unit, 0.03 * unit);
            let corner = tip + vec2(0.2 * unit, 0.0);
            painter.line_segment([tip, corner], stroke);
            painter.line_segment([corner, corner + vec2(0.0, -0.1 * unit)], stroke);
            painter.line_segment([tip, tip + vec2(0.06, -0.05) * unit], stroke);
            painter.line_segment([tip, tip + vec2(0.06, 0.05) * unit], stroke);
        }
        "Shift" => {
            let font = theme::legend(0.2 * unit);
            painter.text(
                c + vec2(0.1 * unit, 0.0),
                Align2::CENTER_CENTER,
                "Shift",
                font,
                color,
            );
            shift_icon(painter, c + vec2(-0.32 * unit, 0.0), 0.09 * unit, stroke);
        }
        "Menu" => {
            // Menu icon: a sheet of paper with lines.
            let r = Rect::from_center_size(c, vec2(0.18, 0.22) * unit);
            painter.rect_stroke(r, 1.0, stroke, StrokeKind::Inside);
            for k in 1..=3 {
                let y = r.top() + r.height() * k as f32 / 4.0;
                painter.line_segment(
                    [
                        pos2(r.left() + 0.04 * unit, y),
                        pos2(r.right() - 0.04 * unit, y),
                    ],
                    Stroke::new(1.0, color),
                );
            }
        }
        _ => {
            if let Some(up) = shifted(text) {
                let font = theme::legend(0.26 * unit);
                painter.text(
                    c,
                    Align2::CENTER_CENTER,
                    format!("{text} {up}"),
                    font,
                    color,
                );
                return;
            }
            let text = if text == "PrtSc" { "Print" } else { text };
            let n = text.chars().count();
            let size = unit
                * if n == 1 {
                    0.34
                } else if n <= 3 {
                    0.24
                } else {
                    0.2
                };
            let room = top.width() - 0.1 * unit;
            let font = theme::legend(size.min(room / (n as f32 * 0.5)));
            painter.text(c, Align2::CENTER_CENTER, text, font, color);
        }
    }
}

/// Shift arrow: the outline of an up arrow.
fn shift_icon(painter: &egui::Painter, c: Pos2, r: f32, stroke: Stroke) {
    let pts = vec![
        c + vec2(0.0, -r),
        c + vec2(r, 0.0),
        c + vec2(0.45 * r, 0.0),
        c + vec2(0.45 * r, r),
        c + vec2(-0.45 * r, r),
        c + vec2(-0.45 * r, 0.0),
        c + vec2(-r, 0.0),
        c + vec2(0.0, -r),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Drawn arrow: the interface font has no such glyphs.
fn arrow(painter: &egui::Painter, c: Pos2, r: f32, which: &str, color: Color32) {
    let d = match which {
        "←" => vec2(-1.0, 0.0),
        "→" => vec2(1.0, 0.0),
        "↑" => vec2(0.0, -1.0),
        _ => vec2(0.0, 1.0),
    } * r;
    let side = vec2(-d.y, d.x) * 0.75;
    let stroke = Stroke::new((r * 0.28).max(1.2), color);
    let tip = c + d;
    painter.line_segment([c - d, tip], stroke);
    painter.line_segment([tip, c + side * 0.9], stroke);
    painter.line_segment([tip, c - side * 0.9], stroke);
}

/// Thumbnail with only the lights, for the effect cards.
pub fn miniature(painter: &egui::Painter, rect: Rect, lights: &[Color32; LEDS]) {
    let unit = rect.width() / SIZE.x;
    for key in keys() {
        let min = pos2(rect.left() + key.x * unit, rect.top() + key.y * unit);
        let r = Rect::from_min_size(min, vec2(key.w, 1.0) * unit).shrink(0.09 * unit);
        let light = key.led.map_or(Color32::BLACK, |l| lights[usize::from(l)]);
        painter.rect_filled(
            r,
            1.0,
            mix(Color32::from_rgb(48, 48, 52), light, level(light).sqrt()),
        );
    }
}

pub fn miniature_height(width: f32) -> f32 {
    width / SIZE.x * SIZE.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_led_has_one_key_and_keys_do_not_overlap() {
        let mut leds: Vec<u8> = keys().iter().filter_map(|k| k.led).collect();
        leds.sort_unstable();
        assert_eq!(leds, (0..LEDS as u8).collect::<Vec<_>>());
        let mut positions: Vec<u8> = keys().iter().map(|k| k.position).collect();
        positions.sort_unstable();
        positions.dedup();
        assert_eq!(positions.len(), LEDS);
        for (i, a) in keys().iter().enumerate() {
            for b in &keys()[..i] {
                let apart = a.y != b.y || a.x + a.w <= b.x + 1e-4 || b.x + b.w <= a.x + 1e-4;
                assert!(apart, "{} sobre {}", a.position, b.position);
            }
            assert!(a.x + a.w <= SIZE.x + 1e-4);
        }
    }

    #[test]
    fn every_key_sits_in_a_well() {
        let inside = |k: &Key| {
            WELLS.iter().any(|&(x, y, w, h)| {
                k.x >= x - 1e-4
                    && k.x + k.w <= x + w + 1e-4
                    && k.y >= y - 1e-4
                    && k.y + 1.0 <= y + h + 1e-4
            })
        };
        for k in keys() {
            assert!(inside(k), "tecla {} fora dos rebaixos", k.position);
        }
        assert!(keys().iter().any(|k| k.position == FN));
    }
}
