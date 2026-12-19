//! "Gradient wave" animation: a gradient of colors of the user's choice that slides across the
//! keyboard. The firmware's wave has a fixed palette, so the app draws each frame and sends it in
//! per-key mode (like the sound effect): it needs project firmware v6 and the app open.

use gmk87_proto::lighting::{Rgb, LEDS, MAX_SPEED};

use crate::gradient::Gradient;

/// App-only effect number (the firmware stops at 18; per-key mode is 0x55; sound is 0x60).
pub const WAVE: u8 = 0x61;

/// Turns per second at each speed (0 to [`MAX_SPEED`]): from calm to fast.
pub fn turns_per_second(speed: u8) -> f32 {
    0.05 * 2f32.powi(i32::from(speed.min(MAX_SPEED)))
}

/// The keys at time `t` (seconds), in LED order, at full brightness. One turn of the gradient
/// spans the keyboard along its direction; `reverse` makes it run the other way.
pub fn frame(g: &Gradient, speed: u8, t: f64) -> [Rgb; LEDS] {
    let all: Vec<u8> = (0..LEDS as u8).collect();
    let mut out = [[0u8; 3]; LEDS];
    let run = if g.reverse { -1.0 } else { 1.0 };
    let shift = run * turns_per_second(speed) * t as f32;
    for (led, u) in g.positions(&all) {
        // `u` follows the direction; from the center, the colors leave it for the edges.
        out[usize::from(led)] = g.at_loop(u - shift);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_move_with_time_and_loop() {
        let g = Gradient::wave_default();
        let a = frame(&g, 2, 0.0);
        let b = frame(&g, 2, 0.5);
        assert_ne!(a, b);
        // A whole number of turns brings the picture back.
        let turn = 1.0 / f64::from(turns_per_second(2));
        let c = frame(&g, 2, turn);
        for (x, y) in a.iter().zip(&c) {
            for k in 0..3 {
                assert!(x[k].abs_diff(y[k]) <= 1);
            }
        }
    }

    #[test]
    fn reverse_runs_the_other_way() {
        let g = Gradient::wave_default();
        let r = Gradient {
            reverse: true,
            ..g.clone()
        };
        assert_ne!(frame(&g, 2, 1.0), frame(&r, 2, 1.0));
        assert_eq!(frame(&g, 2, 0.0), frame(&r, 2, 0.0));
    }

    #[test]
    fn faster_speeds_turn_faster() {
        assert!(turns_per_second(4) > turns_per_second(0));
    }
}
