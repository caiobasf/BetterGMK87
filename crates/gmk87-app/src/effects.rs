//! Preview of the lighting effects. The colors were taken from the firmware itself, running in
//! the simulator (`simulador --luzes` and `firmware/ferramentas/luzes_png.py`).

use std::sync::OnceLock;

use eframe::egui::Color32;
use gmk87_proto::lighting::{Lighting, Rgb, EFFECTS, LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY};

pub use crate::sound::SOUND;

const ROWS: usize = 200;

/// Descriptive name and whether the effect reacts to keypresses.
pub const NAMES: [(&str, bool); EFFECTS as usize] = [
    ("Apagado", false),
    ("Onda", false),
    ("Varredura", false),
    ("Serpente", false),
    ("Ciclo de cores", false),
    ("Respiração", false),
    ("Expansão", false),
    ("Rastro", true),
    ("Ondulação", true),
    ("Fileira", true),
    ("Faíscas", true),
    ("Mosaico", false),
    ("Cascata", false),
    ("Leque", false),
    ("Cometas", false),
    ("Estrelas", false),
    ("Diagonal", false),
    ("Pulso", false),
    ("Anéis", false),
];

/// These ignore the chosen color.
pub fn own_colors(effect: u8) -> bool {
    matches!(effect, 4 | 11 | 12 | 17 | 18)
}

/// Base layer: effects that run on their own, plus the app's sound effect.
pub fn base() -> Vec<u8> {
    (1..EFFECTS)
        .filter(|&e| !NAMES[usize::from(e)].1)
        .chain([SOUND])
        .collect()
}

/// Reaction: effects that light up the keys being pressed.
pub fn reactions() -> Vec<u8> {
    (1..EFFECTS).filter(|&e| NAMES[usize::from(e)].1).collect()
}

/// Effects drawn by the app frame by frame (in per-key mode on the keyboard).
pub fn drawn_by_app(effect: u8) -> bool {
    effect == SOUND
}

fn atlas() -> &'static [u8] {
    static ATLAS: OnceLock<Vec<u8>> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let png = include_bytes!("../../../assets/luzes/efeitos.png");
        let img = image::load_from_memory(png)
            .expect("assets/luzes/efeitos.png")
            .into_rgb8();
        assert_eq!(
            img.dimensions(),
            (LEDS as u32, (2 * ROWS * EFFECTS as usize) as u32)
        );
        img.into_raw()
    })
}

/// LED colors at time `t` (seconds). The timing is approximate.
pub fn colors(l: &Lighting, keys: &[Rgb; LEDS], t: f64) -> [Color32; LEDS] {
    let level = f32::from(l.brightness) / f32::from(MAX_BRIGHTNESS);
    // The eye sees dim light as brighter than the number says.
    let level = level.powf(0.6);
    let scale = |c: Rgb| {
        let [r, g, b] = c.map(|v| (f32::from(v) * level) as u8);
        Color32::from_rgb(r, g, b)
    };
    if l.effect == PER_KEY {
        return std::array::from_fn(|i| scale(keys[i]));
    }
    if l.effect == SOUND {
        let frame = crate::sound::frame(l.color, l.rainbow);
        return std::array::from_fn(|i| scale(frame[i]));
    }
    let rows_per_second = 83.0 / f64::from(MAX_SPEED - l.speed.min(MAX_SPEED) + 1);
    let row = (t * rows_per_second) as usize % ROWS;
    let tinted = !l.rainbow && !own_colors(l.effect);
    let block = usize::from(!tinted) * EFFECTS as usize + usize::from(l.effect.min(EFFECTS - 1));
    let start = (block * ROWS + row) * LEDS * 3;
    let data = &atlas()[start..start + LEDS * 3];
    std::array::from_fn(|i| {
        let px = [data[3 * i], data[3 * i + 1], data[3 * i + 2]];
        scale(if tinted {
            l.color
                .map(|c| (u16::from(c) * u16::from(px[0]) / 255) as u8)
        } else {
            px
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_follow_color_brightness_and_off() {
        let keys = [[9, 9, 9]; LEDS];
        let mut l = Lighting {
            effect: 0,
            rainbow: false,
            color: [0, 0, 255],
            ..Lighting::default()
        };
        assert!(colors(&l, &keys, 1.0).iter().all(|c| *c == Color32::BLACK));
        l.effect = 6;
        let lit = colors(&l, &keys, 3.0);
        assert!(lit.iter().any(|c| c.b() > 200));
        assert!(lit.iter().all(|c| c.r() == 0 && c.g() == 0));
        l.brightness = 0;
        assert!(colors(&l, &keys, 3.0).iter().all(|c| *c == Color32::BLACK));
        for effect in 1..EFFECTS {
            let l = Lighting {
                effect,
                ..Lighting::default()
            };
            let any = (0..40).any(|k| {
                colors(&l, &keys, f64::from(k) * 0.2)
                    .iter()
                    .any(|c| *c != Color32::BLACK)
            });
            assert!(any, "efeito {effect} sempre apagado");
        }
    }
}
