//! O teclado desenhado: 85 teclas, tela e botão giratório, nas posições do GMK87.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Shadow, Stroke, StrokeKind,
    TextureHandle, Vec2,
};
use gmk87_proto::lighting::LEDS;

use crate::theme;

/// Tecla desenhada. `position` é a do firmware (15 por linha).
pub struct Key {
    pub position: u8,
    pub led: Option<u8>,
    x: f32,
    y: f32,
    w: f32,
}

impl Key {
    /// Centro da tecla, em teclas a partir do canto de cima à esquerda.
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + 0.5)
    }
}

/// Botão giratório (a função de apertar).
pub const KNOB: u8 = 14;
/// Largura e altura do teclado, em teclas.
pub const WIDTH_KEYS: f32 = SIZE.x;
pub const HEIGHT_KEYS: f32 = SIZE.y;
/// Tamanho em teclas, sem a borda.
const SIZE: Vec2 = vec2(18.25, 6.25);
const EDGE: f32 = 0.35;
/// Letra das teclas e ponteiro do botão: o teclado desenhado é escuro nos dois temas.
const LEGEND: Color32 = Color32::from_rgb(237, 237, 239);

/// Posição, LED e largura de cada tecla, uma fileira por vez.
pub fn keys() -> &'static [Key] {
    static KEYS: std::sync::OnceLock<Vec<Key>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| {
        let mut out = Vec::new();
        // (x, y, largura, primeira posição, primeiro LED, quantas)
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
    /// Posições marcadas com contorno.
    pub selected: Option<u8>,
    /// Posições com um ponto (função trocada).
    pub changed: &'a dyn Fn(u8) -> bool,
    pub screen: Option<&'a TextureHandle>,
    /// O que desenhar se não houver imagem: hora do relógio original.
    pub clock: String,
    /// Cor do LED lateral, embaixo do Page Down (`None`: não desenhar).
    pub side: Option<Color32>,
}

#[derive(Default)]
pub struct Touch {
    /// Clicou no LED lateral.
    pub side: bool,
    /// Tecla clicada agora.
    pub clicked: Option<u8>,
    /// Tecla sob o cursor com o botão apertado (para pintar arrastando).
    pub pressed: Option<u8>,
    pub screen: bool,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Quanto a luz aparece, pelo canal mais forte.
fn level(c: Color32) -> f32 {
    f32::from(c.r().max(c.g()).max(c.b())) / 255.0
}

pub fn height_for(width: f32) -> f32 {
    width / (SIZE.x + 2.0 * EDGE) * (SIZE.y + 2.0 * EDGE)
}

pub fn show(ui: &mut egui::Ui, width: f32, view: &View<'_>) -> Touch {
    let unit = width / (SIZE.x + 2.0 * EDGE);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, height_for(width)), Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(24.0));
    let radius = |r: f32| CornerRadius::same((r * unit).round().clamp(1.0, 60.0) as u8);
    let origin = rect.min + Vec2::splat(EDGE * unit);
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(origin + vec2(x, y) * unit, vec2(w, h) * unit)
    };

    // Corpo: lateral e placa.
    painter.rect_filled(rect, radius(0.3), Color32::from_rgb(46, 46, 50));
    let plate = rect.shrink(0.11 * unit);
    painter.rect_filled(plate, radius(0.22), Color32::from_rgb(13, 13, 14));

    let pointer = response.hover_pos().or(response.interact_pointer_pos());
    let down = ui.input(|i| i.pointer.primary_down()) && response.is_pointer_button_down_on();
    let mut touch = Touch::default();
    let gap = 0.045 * unit;

    // A luz vaza entre as teclas: primeiro todas as luzes, depois as teclas por cima.
    for key in keys() {
        let light = key
            .led
            .map_or(Color32::BLACK, |l| view.lights[usize::from(l)]);
        let l = level(light);
        if l > 0.02 {
            let cap = at(key.x, key.y, key.w, 1.0).shrink(gap);
            let glow = Shadow {
                offset: [0, 0],
                blur: (0.34 * unit) as u8,
                spread: (0.07 * unit) as u8,
                color: light.gamma_multiply(0.75 * l.sqrt()),
            };
            painter.add(glow.as_shape(cap, radius(0.14)));
        }
    }
    let mut hovered = None;
    for key in keys() {
        let cap = at(key.x, key.y, key.w, 1.0).shrink(gap);
        let light = key
            .led
            .map_or(Color32::BLACK, |l| view.lights[usize::from(l)]);
        let l = level(light);
        let over = pointer.is_some_and(|p| cap.contains(p));
        if over {
            hovered = Some(key.position);
        }
        let press = if over && down { 0.02 * unit } else { 0.0 };
        let side = mix(Color32::from_rgb(30, 30, 33), light, 0.34 * l);
        painter.rect_filled(cap, radius(0.14), side);
        let top = Rect::from_min_max(
            cap.min + vec2(0.09 * unit, 0.05 * unit + press),
            cap.max - vec2(0.09 * unit, 0.15 * unit - press),
        );
        let base = if over {
            Color32::from_rgb(70, 70, 75)
        } else {
            Color32::from_rgb(52, 52, 57)
        };
        painter.rect_filled(top, radius(0.1), mix(base, light, 0.13 * l));
        let text = (view.labels)(key.position);
        if !text.is_empty() {
            let n = text.chars().count();
            let size = unit
                * if n == 1 {
                    0.34
                } else if n <= 3 {
                    0.27
                } else {
                    0.215
                };
            let room = top.width() - 0.1 * unit;
            let font = theme::legend(size.min(room / (n as f32 * 0.5)));
            let white = mix(LEGEND, Color32::WHITE, 0.3);
            let color = mix(white, light, 0.55 * l);
            if n == 1 && "←→↑↓".contains(&text) {
                arrow(&painter, top.center(), 0.15 * unit, &text, color);
            } else {
                painter.text(top.center(), Align2::CENTER_CENTER, text, font, color);
            }
        }
        if (view.changed)(key.position) {
            let dot = top.right_top() + vec2(-0.12, 0.12) * unit;
            painter.circle_filled(dot, 0.055 * unit, theme::accent());
        }
        if view.selected == Some(key.position) {
            painter.rect_stroke(
                cap,
                radius(0.14),
                Stroke::new(2.0, theme::accent()),
                StrokeKind::Outside,
            );
        }
    }

    // LED lateral: a faixa no vão embaixo do Page Down.
    let mut side_over = false;
    if let Some(light) = view.side {
        let bar = at(17.3, 3.42, 0.9, 0.2);
        let l = level(light);
        if l > 0.02 {
            let glow = Shadow {
                offset: [0, 0],
                blur: (0.4 * unit) as u8,
                spread: (0.06 * unit) as u8,
                color: light.gamma_multiply(0.85 * l.sqrt()),
            };
            painter.add(glow.as_shape(bar, radius(0.1)));
        }
        painter.rect_filled(bar, radius(0.1), mix(Color32::from_rgb(40, 40, 44), light, l.sqrt()));
        side_over = pointer.is_some_and(|p| bar.expand(0.15 * unit).contains(p));
        if side_over {
            painter.rect_stroke(
                bar.expand(2.0),
                radius(0.12),
                Stroke::new(1.5, theme::accent()),
                StrokeKind::Outside,
            );
        }
    }

    // Tela: 16:9, num recorte da placa.
    let window = at(15.3, 0.0, 1.95, 1.05);
    painter.rect_filled(window, radius(0.1), Color32::from_rgb(5, 6, 7));
    let h = window.height() - 0.08 * unit;
    let lcd = Rect::from_center_size(window.center(), vec2(h * 240.0 / 135.0, h));
    if let Some(texture) = view.screen {
        egui::Image::new(texture).paint_at(ui, lcd);
    } else {
        painter.rect_filled(lcd, 0.0, Color32::from_rgb(0, 117, 148));
        painter.text(
            lcd.center(),
            Align2::CENTER_CENTER,
            &view.clock,
            theme::legend(0.5 * unit),
            Color32::from_rgb(198, 255, 247),
        );
    }
    let screen_over = pointer.is_some_and(|p| window.contains(p));
    if screen_over {
        painter.rect_stroke(
            window,
            radius(0.1),
            Stroke::new(2.0, theme::accent()),
            StrokeKind::Outside,
        );
    }

    // Botão giratório.
    let knob = at(17.35, 0.04, 0.96, 0.96);
    let (c, r) = (knob.center(), knob.width() / 2.0);
    let over = pointer.is_some_and(|p| p.distance(c) < r);
    if over {
        hovered = Some(KNOB);
    }
    painter.circle_filled(c, r, Color32::from_rgb(34, 34, 37));
    for k in 0..28 {
        let a = std::f32::consts::TAU * k as f32 / 28.0;
        let d = vec2(a.cos(), a.sin());
        painter.line_segment([c + d * r * 0.86, c + d * r], Stroke::new(1.0, theme::line()));
    }
    let face = if over { 84 } else { 68 };
    painter.circle_filled(c, r * 0.8, Color32::from_rgb(face, face, face + 3));
    painter.line_segment(
        [c + vec2(0.0, -r * 0.72), c + vec2(0.0, -r * 0.42)],
        Stroke::new(2.0, LEGEND),
    );
    if view.selected == Some(KNOB) {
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

/// Seta desenhada: a letra da interface não tem esses sinais.
fn arrow(painter: &egui::Painter, c: egui::Pos2, r: f32, which: &str, color: Color32) {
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

/// Miniatura só com as luzes, para os cartões de efeito.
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
}
