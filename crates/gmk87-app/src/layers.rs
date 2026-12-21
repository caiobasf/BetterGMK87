//! Blends the visible lighting layers into one picture, key by key. The page draws it on the
//! keyboard preview and the worker sends it, frame by frame, when the keyboard cannot run the
//! layers by itself.

use std::sync::OnceLock;
use std::time::Instant;

use eframe::egui::Color32;
use gmk87_proto::lighting::{Lighting, Rgb, LEDS, MAX_BRIGHTNESS};

use crate::effects;
use crate::keyboard_settings::{KeyboardSettings, Plan, SavedLight};

/// Seconds since the first call: the common clock of the page and the worker.
pub fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// One layer at time `t`, with its brightness applied and nothing below it.
pub fn layer_frame(a: &SavedLight, t: f64) -> [Rgb; LEDS] {
    let full: [Rgb; LEDS] = match a.effect {
        effects::SOUND => crate::sound::frame(a.color, a.rainbow),
        effects::WAVE => crate::wave::frame(&a.gradient, a.speed, t),
        _ => {
            let light = Lighting {
                brightness: MAX_BRIGHTNESS,
                ..a.lighting()
            };
            let colors = effects::colors(&light, &a.keys(), t);
            std::array::from_fn(|i| [colors[i].r(), colors[i].g(), colors[i].b()])
        }
    };
    let level = f32::from(a.brightness.min(MAX_BRIGHTNESS)) / f32::from(MAX_BRIGHTNESS);
    full.map(|c| c.map(|v| (f32::from(v) * level).round() as u8))
}

/// The visible layers blended, the first of the list on top. A dark key of a layer lets what is
/// below show through; a lit one covers it, as much as the layer's opacity says. Reaction
/// effects are left out: only the keyboard itself can do them.
pub fn compose(k: &KeyboardSettings, t: f64) -> [Rgb; LEDS] {
    let mut out = [[0u8; 3]; LEDS];
    let layers: Vec<&SavedLight> = k.visible().filter(|a| !effects::reacts(a.effect)).collect();
    for a in layers.into_iter().rev() {
        let alpha = f32::from(a.opacity.min(100)) / 100.0;
        let frame = layer_frame(a, t);
        for (dst, src) in out.iter_mut().zip(frame) {
            if src == [0, 0, 0] {
                continue;
            }
            for c in 0..3 {
                let (d, s) = (f32::from(dst[c]), f32::from(src[c]));
                dst[c] = (d + (s - d) * alpha).round() as u8;
            }
        }
    }
    out
}

/// A frame as the eye sees it (dim light looks brighter than its number).
pub fn eye(frame: [Rgb; LEDS]) -> [Color32; LEDS] {
    frame.map(|c| {
        let [r, g, b] = c.map(|v| ((f32::from(v) / 255.0).powf(0.6) * 255.0).round() as u8);
        Color32::from_rgb(r, g, b)
    })
}

/// What the preview keyboard shows: the same the keyboard will show. `frames` tells whether the
/// connection takes a frame per key (otherwise only the top layer shows).
pub fn preview(k: &KeyboardSettings, t: f64, frames: bool) -> [Color32; LEDS] {
    match k.plan(frames) {
        Plan::Direct { light, keys } => effects::colors(&light, &keys, t),
        Plan::Composed => eye(compose(k, t)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_proto::lighting::PER_KEY;

    fn per_key(color: Rgb, led: usize) -> SavedLight {
        let mut keys = vec![[0u8; 3]; LEDS];
        keys[led] = color;
        SavedLight {
            effect: PER_KEY,
            key_colors: keys,
            brightness: MAX_BRIGHTNESS,
            ..SavedLight::default()
        }
    }

    fn settings(layers: Vec<SavedLight>) -> KeyboardSettings {
        let mut k = KeyboardSettings::default();
        k.animations = layers;
        k.layers_ready = true;
        k
    }

    #[test]
    fn the_top_layer_covers_the_one_below_where_it_is_lit() {
        let k = settings(vec![per_key([255, 0, 0], 1), per_key([0, 0, 255], 1)]);
        assert_eq!(compose(&k, 0.0)[1], [255, 0, 0]);
        let k = settings(vec![per_key([255, 0, 0], 1), per_key([0, 0, 255], 2)]);
        let out = compose(&k, 0.0);
        assert_eq!(
            (out[1], out[2]),
            ([255, 0, 0], [0, 0, 255]),
            "an off key lets the layer below through"
        );
    }

    #[test]
    fn opacity_mixes_with_what_is_below() {
        let mut top = per_key([200, 0, 0], 1);
        top.opacity = 50;
        let k = settings(vec![top, per_key([0, 0, 100], 1)]);
        assert_eq!(compose(&k, 0.0)[1], [100, 0, 50]);
    }

    #[test]
    fn hidden_layers_and_reactions_do_not_show() {
        let mut hidden = per_key([255, 0, 0], 1);
        hidden.visible = false;
        assert_eq!(compose(&settings(vec![hidden]), 0.0), [[0; 3]; LEDS]);
        let reaction = SavedLight {
            effect: 8,
            ..SavedLight::default()
        };
        assert_eq!(compose(&settings(vec![reaction]), 1.0), [[0; 3]; LEDS]);
    }

    #[test]
    fn brightness_scales_the_layer() {
        let mut a = per_key([200, 100, 0], 0);
        a.brightness = MAX_BRIGHTNESS / 3;
        let out = compose(&settings(vec![a]), 0.0);
        assert_eq!(out[0], [67, 33, 0]);
    }

    #[test]
    fn the_wave_layer_fills_the_keyboard_and_moves() {
        let wave = SavedLight {
            effect: effects::WAVE,
            brightness: MAX_BRIGHTNESS,
            ..SavedLight::default()
        };
        let k = settings(vec![wave]);
        let (a, b) = (compose(&k, 0.0), compose(&k, 2.0));
        assert!(a.iter().filter(|c| **c != [0; 3]).count() > 60);
        assert_ne!(a, b);
    }
}
