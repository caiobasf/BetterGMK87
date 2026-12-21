//! Gradient and rainbow for per-key color: each key takes the color at its position.

use gmk87_proto::lighting::Rgb;
use serde::{Deserialize, Serialize};

use crate::board;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
    Diagonal,
    Center,
}

impl Direction {
    pub const ALL: [Self; 4] = [
        Self::Horizontal,
        Self::Vertical,
        Self::Diagonal,
        Self::Center,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Diagonal => "Diagonal",
            Self::Center => "From center",
        }
    }
}

pub const PRESETS: [(&str, &[Rgb]); 6] = [
    ("Rainbow", &[]),
    ("Sunset", &[[255, 96, 0], [255, 0, 96], [128, 0, 255]]),
    ("Ocean", &[[0, 255, 200], [0, 120, 255], [80, 0, 255]]),
    ("Fire", &[[255, 0, 0], [255, 96, 0], [255, 220, 0]]),
    ("Aurora", &[[0, 255, 80], [0, 230, 255], [180, 0, 255]]),
    ("Candy", &[[255, 80, 200], [160, 120, 255], [80, 220, 255]]),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gradient {
    /// Rainbow (ignores `stops`).
    pub rainbow: bool,
    /// 2 to [`MAX_STOPS`] colors.
    pub stops: Vec<Rgb>,
    pub direction: Direction,
    pub reverse: bool,
}

pub const MAX_STOPS: usize = 6;

/// Rainbow that loops back to red: the animated wave's default.
pub const RAINBOW_STOPS: [Rgb; 6] = [
    [255, 0, 0],
    [255, 255, 0],
    [0, 255, 0],
    [0, 255, 255],
    [0, 0, 255],
    [255, 0, 255],
];

/// Wave presets; all loop (the last color blends into the first).
pub const WAVE_PRESETS: [(&str, &[Rgb]); 6] = [
    ("Rainbow", &RAINBOW_STOPS),
    ("Sunset", &[[255, 96, 0], [255, 0, 96], [128, 0, 255]]),
    ("Ocean", &[[0, 255, 200], [0, 120, 255], [80, 0, 255]]),
    ("Fire", &[[255, 0, 0], [255, 96, 0], [255, 220, 0]]),
    ("Aurora", &[[0, 255, 80], [0, 230, 255], [180, 0, 255]]),
    ("Candy", &[[255, 80, 200], [160, 120, 255], [80, 220, 255]]),
];

impl Default for Gradient {
    fn default() -> Self {
        Self {
            rainbow: true,
            stops: PRESETS[1].1.to_vec(),
            direction: Direction::Horizontal,
            reverse: false,
        }
    }
}

impl Gradient {
    pub fn wave_default() -> Self {
        Self {
            rainbow: false,
            stops: RAINBOW_STOPS.to_vec(),
            direction: Direction::Horizontal,
            reverse: false,
        }
    }

    /// Looping color at `phase` (any real number; 1.0 is a full turn).
    pub fn at_loop(&self, phase: f32) -> Rgb {
        let stops: &[Rgb] = if self.stops.len() < 2 {
            &RAINBOW_STOPS
        } else {
            &self.stops
        };
        let n = stops.len();
        let x = phase.rem_euclid(1.0) * n as f32;
        let i = (x.floor() as usize).min(n - 1);
        mix(stops[i], stops[(i + 1) % n], x - i as f32)
    }

    /// Color at `t`, 0 to 1.
    pub fn at(&self, t: f32) -> Rgb {
        let t = if self.reverse { 1.0 - t } else { t }.clamp(0.0, 1.0);
        if self.rainbow || self.stops.len() < 2 {
            // Red to violet, not back to red: start and end stay different.
            return hue(t * 300.0);
        }
        let span = (self.stops.len() - 1) as f32;
        let x = t * span;
        let i = (x.floor() as usize).min(self.stops.len() - 2);
        mix(self.stops[i], self.stops[i + 1], x - i as f32)
    }

    pub fn paint(&self, leds: &[u8]) -> Vec<(u8, Rgb)> {
        self.positions(leds)
            .into_iter()
            .map(|(led, v)| (led, self.at(v)))
            .collect()
    }

    pub fn positions(&self, leds: &[u8]) -> Vec<(u8, f32)> {
        let points: Vec<(u8, f32)> = board::keys()
            .iter()
            .filter_map(|k| Some((k.led?, k)))
            .filter(|(led, _)| leds.contains(led))
            .map(|(led, k)| {
                let (x, y) = k.center();
                let v = match self.direction {
                    Direction::Horizontal => x,
                    Direction::Vertical => y,
                    // Keys are wider than tall: the diagonal weighs both equally.
                    Direction::Diagonal => x / board::WIDTH_KEYS + y / board::HEIGHT_KEYS,
                    Direction::Center => {
                        let dx = (x - board::WIDTH_KEYS / 2.0) / board::WIDTH_KEYS;
                        let dy = (y - board::HEIGHT_KEYS / 2.0) / board::HEIGHT_KEYS;
                        (dx * dx + dy * dy).sqrt()
                    }
                };
                (led, v)
            })
            .collect();
        let (lo, hi) = points
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &(_, v)| {
                (lo.min(v), hi.max(v))
            });
        let range = (hi - lo).max(1e-6);
        points
            .into_iter()
            .map(|(led, v)| (led, (v - lo) / range))
            .collect()
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| {
        (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8
    })
}

/// Fully saturated color of hue `h` (degrees): what LEDs display best.
pub fn hue(h: f32) -> Rgb {
    let h = h.rem_euclid(360.0) / 60.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    [r, g, b].map(|c: f32| (c * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_proto::lighting::LEDS;

    #[test]
    fn stops_are_hit_at_the_ends_and_middle() {
        let g = Gradient {
            rainbow: false,
            stops: vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]],
            ..Gradient::default()
        };
        assert_eq!(g.at(0.0), [255, 0, 0]);
        assert_eq!(g.at(0.5), [0, 255, 0]);
        assert_eq!(g.at(1.0), [0, 0, 255]);
        let r = Gradient { reverse: true, ..g };
        assert_eq!(r.at(0.0), [0, 0, 255]);
    }

    #[test]
    fn looping_gradient_comes_back_to_where_it_started() {
        let g = Gradient::wave_default();
        assert_eq!(g.at_loop(0.0), [255, 0, 0]);
        assert_eq!(g.at_loop(1.0), g.at_loop(0.0));
        assert_eq!(g.at_loop(-1.0), g.at_loop(0.0));
        assert_eq!(g.at_loop(1.5 / 6.0), [128, 255, 0]);
        let one = Gradient {
            stops: vec![[1, 2, 3]],
            ..Gradient::wave_default()
        };
        assert_eq!(
            one.at_loop(0.0),
            [255, 0, 0],
            "with a single color, it uses the rainbow"
        );
    }

    #[test]
    fn wave_presets_have_between_two_and_six_stops() {
        for (name, stops) in WAVE_PRESETS {
            assert!((2..=MAX_STOPS).contains(&stops.len()), "{name}");
        }
    }

    #[test]
    fn horizontal_rainbow_goes_from_red_on_the_left_to_violet_on_the_right() {
        let all: Vec<u8> = (0..LEDS as u8).collect();
        let painted = Gradient::default().paint(&all);
        assert_eq!(painted.len(), LEDS);
        let color = |led: u8| painted.iter().find(|(l, _)| *l == led).unwrap().1;
        assert_eq!(color(0), [255, 0, 0]);
        assert_eq!(color(84), hue(300.0));
    }

    #[test]
    fn every_direction_paints_only_the_chosen_keys() {
        for direction in Direction::ALL {
            let g = Gradient {
                direction,
                ..Gradient::default()
            };
            let painted = g.paint(&[33, 49, 50, 51]);
            let mut leds: Vec<u8> = painted.iter().map(|(l, _)| *l).collect();
            leds.sort_unstable();
            assert_eq!(leds, [33, 49, 50, 51]);
        }
    }
}
