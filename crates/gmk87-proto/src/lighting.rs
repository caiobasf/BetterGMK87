//! Key lighting. With the project firmware it goes over VIA, on the cable or 2.4G, and only
//! changes the keyboard's RAM; with the stock firmware, through the 48-byte config, on the cable.
//!
//! Effects, limits and the color table were read from V0111 (`firmware/README.md`).

use crate::config::{offset, Config};
use crate::error::{Error, Result};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, LAYER_BYTES, VIA_PACKET};

/// Keyboard LEDs, one per key (the rotary knob has none).
pub const LEDS: usize = 85;
/// Built-in effects: 0 (off) to 18.
pub const EFFECTS: u8 = 19;
/// Hidden firmware effect: each key with its own color.
pub const PER_KEY: u8 = 0x55;
pub const MAX_BRIGHTNESS: u8 = 9;
pub const MAX_SPEED: u8 = 4;

const KEY_COLORS: u8 = 0x1C;
const SET: u8 = 0x1D;
const GET: u8 = 0x1E;
/// LEDs per packet.
const CHUNK: usize = 9;
const TRIES: usize = 3;

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lighting {
    /// 0–18 or [`PER_KEY`].
    pub effect: u8,
    /// 0–9.
    pub brightness: u8,
    /// 0 (slow) to 4 (fast).
    pub speed: u8,
    /// The effect uses its own colors instead of `color`.
    pub rainbow: bool,
    /// The keyboard uses the closest color in its own table ([`nearest`]).
    pub color: Rgb,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            effect: 1,
            brightness: MAX_BRIGHTNESS,
            speed: 2,
            rainbow: true,
            color: [0, 255, 255],
        }
    }
}

impl Lighting {
    fn check(&self) -> Result<()> {
        if (self.effect >= EFFECTS && self.effect != PER_KEY)
            || self.brightness > MAX_BRIGHTNESS
            || self.speed > MAX_SPEED
        {
            return Err(Error::InvalidValue(format!(
                "luz fora dos limites: {self:?}"
            )));
        }
        Ok(())
    }

    /// Reads from the stock firmware's config.
    pub fn from_config(config: &Config) -> Self {
        Self {
            effect: config.byte(offset::UNDERGLOW_EFFECT),
            brightness: config
                .byte(offset::UNDERGLOW_BRIGHTNESS)
                .min(MAX_BRIGHTNESS),
            speed: MAX_SPEED.saturating_sub(config.byte(offset::UNDERGLOW_SPEED)),
            rainbow: config.byte(offset::UNDERGLOW_RAINBOW) != 0,
            color: std::array::from_fn(|i| config.byte(offset::UNDERGLOW_RGB + i)),
        }
    }

    /// Changes only the lighting bytes of the config. Per-key mode is not offered on the stock
    /// firmware.
    pub fn write_to(&self, config: &mut Config) -> Result<()> {
        self.check()?;
        if self.effect == PER_KEY {
            return Err(Error::InvalidValue(
                "cor por tecla precisa do firmware do projeto".into(),
            ));
        }
        config.set_lighting(
            self.effect,
            self.brightness,
            MAX_SPEED - self.speed,
            self.rainbow,
            self.color,
        );
        Ok(())
    }
}

/// Side LED, under Page Down: 3 LEDs (85–87 in the firmware's color frame). Config: 28
/// mode, 29 brightness, 31 rainbow, 32 color index (`firmware/README.md`, "LED lateral").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideLight {
    /// See [`SIDE_MODES`]; 4 and 5 do not light up and 7 or more freezes the LEDs, so they are
    /// rejected.
    pub mode: u8,
    /// 0–9. In steady single-color mode, the firmware uses the keys' brightness.
    pub brightness: u8,
    pub rainbow: bool,
    /// The keyboard uses the closest color in its own table ([`nearest`]).
    pub color: Rgb,
}

pub const SIDE_OFF: u8 = 6;
pub const SIDE_STEADY: u8 = 3;
pub const SIDE_BREATHING: u8 = 2;
pub const SIDE_WAVE: u8 = 0;
/// Spinning rainbow: ignores the color and the rainbow flag.
pub const SIDE_SPECTRUM: u8 = 1;

/// Modes that light up (and off), in interface order.
pub const SIDE_MODES: [(u8, &str); 5] = [
    (SIDE_STEADY, "Fixo"),
    (SIDE_BREATHING, "Respiração"),
    (SIDE_WAVE, "Onda"),
    (SIDE_SPECTRUM, "Arco-íris girando"),
    (SIDE_OFF, "Apagado"),
];

const SIDE_SET: u8 = 0x1F;
const SIDE_GET: u8 = 0x20;

impl Default for SideLight {
    fn default() -> Self {
        Self {
            mode: SIDE_STEADY,
            brightness: MAX_BRIGHTNESS,
            rainbow: false,
            color: [255, 96, 0],
        }
    }
}

impl SideLight {
    fn check(&self) -> Result<()> {
        if !SIDE_MODES.iter().any(|(m, _)| *m == self.mode) || self.brightness > MAX_BRIGHTNESS {
            return Err(Error::InvalidValue(format!(
                "LED lateral fora dos limites: {self:?}"
            )));
        }
        Ok(())
    }

    /// Reads from the stock firmware's config.
    pub fn from_config(config: &Config) -> Self {
        Self {
            mode: config.byte(offset::LED_MODE),
            brightness: config.byte(offset::LED_SATURATION).min(MAX_BRIGHTNESS),
            rainbow: config.byte(offset::LED_RAINBOW) != 0,
            color: COLORS[usize::from(config.byte(offset::LED_COLOR))],
        }
    }

    /// Changes only the side LED bytes of the config. Rainbow on is `FF`, as the Fn key writes it.
    pub fn write_to(&self, config: &mut Config) -> Result<()> {
        self.check()?;
        config.set_side_light(
            self.mode,
            self.brightness,
            if self.rainbow { 0xFF } else { 0 },
            nearest(self.color),
        );
        Ok(())
    }
}

/// Side LED right away, through project firmware v7. Only changes RAM.
pub fn apply_side(port: &mut impl ViaPort, side: &SideLight) -> Result<()> {
    side.check()?;
    let args = [
        COMMAND,
        SIDE_SET,
        0,
        0,
        0,
        side.mode,
        side.brightness,
        u8::from(side.rainbow),
        nearest(side.color),
    ];
    send(port, &args, 4).map(|_| ())
}

/// Side LED currently in use (v7).
pub fn read_side(port: &mut impl ViaPort) -> Result<SideLight> {
    let r = send(port, &[COMMAND, SIDE_GET], 4)?;
    Ok(SideLight {
        mode: r[5],
        brightness: r[6].min(MAX_BRIGHTNESS),
        rainbow: r[7] != 0,
        color: COLORS[usize::from(r[8])],
    })
}

/// Index of the firmware table color closest to `c`.
pub fn nearest(c: Rgb) -> u8 {
    let distance = |p: &Rgb| -> i32 {
        // Approximate perceptual weights: green counts the most.
        [(0, 3), (1, 4), (2, 2)]
            .iter()
            .map(|&(i, w)| w * (i32::from(p[i]) - i32::from(c[i])).pow(2))
            .sum()
    };
    (0..=255u8)
        .min_by_key(|&i| distance(&COLORS[usize::from(i)]))
        .unwrap_or(0)
}

/// Setting currently in use, with project firmware v6 onward.
pub fn read(port: &mut impl ViaPort) -> Result<Lighting> {
    let r = send(port, &[COMMAND, GET], 4)?;
    Ok(Lighting {
        effect: r[5],
        brightness: r[6].min(MAX_BRIGHTNESS),
        speed: MAX_SPEED.saturating_sub(r[7]),
        rainbow: r[8] != 0,
        color: COLORS[usize::from(r[9])],
    })
}

/// Applies everything at once (v6 onward).
pub fn apply(port: &mut impl ViaPort, l: &Lighting) -> Result<()> {
    l.check()?;
    let speed = MAX_SPEED - l.speed;
    let args = [
        COMMAND,
        SET,
        0,
        0,
        0,
        l.effect,
        l.brightness,
        speed,
        u8::from(l.rainbow),
        nearest(l.color),
        0,
    ];
    send(port, &args, 4).map(|_| ())
}

/// Color of each key, in LED order (v6 onward). They show up with [`PER_KEY`].
pub fn set_key_colors(port: &mut impl ViaPort, colors: &[Rgb; LEDS]) -> Result<()> {
    for (i, chunk) in colors.chunks(CHUNK).enumerate() {
        let mut args = vec![COMMAND, KEY_COLORS, (i * CHUNK) as u8, chunk.len() as u8, 0];
        args.extend(chunk.iter().flatten());
        send(port, &args, 4)?;
    }
    Ok(())
}

/// V0111's own lighting commands (VIA `0x07`), for project versions before v6. They do not
/// change the rainbow flag nor reach per-key mode.
pub fn apply_via(port: &mut impl ViaPort, l: &Lighting) -> Result<()> {
    l.check()?;
    if l.effect == PER_KEY {
        return Err(Error::InvalidValue(
            "cor por tecla precisa do firmware do projeto v6".into(),
        ));
    }
    for args in [
        [0x07, 3, 1, l.brightness, 0],
        [0x07, 3, 2, l.effect, 0],
        [0x07, 3, 3, l.speed, 0],
        [0x07, 3, 4, nearest(l.color), 255],
    ] {
        exchange(port, &packet(&args), 5)?;
    }
    Ok(())
}

/// Changes a key's function in the keyboard's RAM (VIA `0x05`). `position` is the one from
/// [`crate::via`]: 15 per row.
pub fn set_key(port: &mut impl ViaPort, layer: u8, position: u8, code: u16) -> Result<()> {
    if layer > 3 || usize::from(position) * 2 >= LAYER_BYTES {
        return Err(Error::InvalidValue(format!(
            "tecla {position} da camada {layer}"
        )));
    }
    let [hi, lo] = code.to_be_bytes();
    let args = [0x05, layer, position / 15, position % 15, hi, lo];
    exchange(port, &packet(&args), 6).map(|_| ())
}

fn packet(args: &[u8]) -> [u8; VIA_PACKET] {
    let mut p = [0; VIA_PACKET];
    p[..args.len()].copy_from_slice(args);
    p
}

/// Sends a lighting request; all of them can be repeated with no side effects.
fn send(port: &mut impl ViaPort, args: &[u8], key: usize) -> Result<[u8; VIA_PACKET]> {
    let p = packet(args);
    let mut last = Err(Error::NotProjectFirmware);
    for _ in 0..TRIES {
        last = exchange(port, &p, key);
        match &last {
            Ok(r) if r[4] == 0 => return last,
            Ok(_) => {
                return Err(Error::InvalidValue(
                    "o teclado recusou o ajuste de luz".into(),
                ))
            }
            Err(Error::Timeout { .. }) => {}
            Err(_) => return last,
        }
    }
    last
}

/// The 256 colors the firmware knows (V0111, `0x200211A4`).
pub const COLORS: [Rgb; 256] = [
    [255, 0, 0],
    [255, 96, 0],
    [255, 255, 0],
    [0, 255, 0],
    [0, 255, 255],
    [0, 0, 255],
    [128, 0, 255],
    [255, 255, 255],
    [0, 0, 0],
    [0, 0, 160],
    [255, 0, 0],
    [255, 255, 255],
    [0, 255, 255],
    [192, 192, 192],
    [0, 0, 255],
    [128, 128, 128],
    [255, 0, 128],
    [255, 128, 64],
    [128, 0, 128],
    [128, 64, 0],
    [255, 255, 0],
    [128, 0, 0],
    [0, 255, 0],
    [128, 128, 0],
    [255, 0, 255],
    [64, 128, 128],
    [0, 0, 0],
    [70, 62, 63],
    [74, 67, 68],
    [78, 72, 72],
    [84, 78, 79],
    [89, 84, 84],
    [95, 90, 89],
    [105, 101, 101],
    [109, 105, 104],
    [116, 113, 112],
    [115, 111, 110],
    [97, 109, 126],
    [101, 115, 131],
    [100, 109, 126],
    [109, 123, 141],
    [76, 120, 126],
    [76, 125, 126],
    [128, 109, 126],
    [94, 90, 128],
    [78, 56, 126],
    [21, 27, 84],
    [43, 56, 86],
    [37, 56, 60],
    [70, 62, 65],
    [21, 27, 141],
    [21, 49, 126],
    [52, 45, 126],
    [43, 96, 222],
    [48, 110, 255],
    [37, 84, 199],
    [59, 185, 255],
    [56, 172, 236],
    [53, 116, 236],
    [48, 144, 199],
    [37, 88, 126],
    [21, 137, 255],
    [21, 125, 236],
    [21, 105, 199],
    [21, 62, 126],
    [43, 84, 126],
    [72, 99, 160],
    [105, 96, 236],
    [141, 56, 201],
    [122, 93, 199],
    [132, 103, 215],
    [145, 114, 236],
    [158, 123, 255],
    [114, 143, 206],
    [72, 138, 199],
    [86, 165, 236],
    [92, 179, 255],
    [101, 158, 199],
    [65, 98, 126],
    [115, 124, 161],
    [115, 124, 161],
    [152, 175, 199],
    [246, 53, 138],
    [246, 53, 138],
    [228, 49, 127],
    [245, 40, 135],
    [228, 40, 124],
    [125, 5, 63],
    [202, 34, 107],
    [193, 40, 105],
    [125, 5, 65],
    [125, 5, 82],
    [227, 49, 157],
    [255, 0, 255],
    [244, 51, 255],
    [192, 49, 199],
    [176, 72, 181],
    [196, 90, 236],
    [106, 40, 126],
    [142, 53, 239],
    [137, 59, 255],
    [70, 27, 126],
    [87, 27, 126],
    [125, 27, 126],
    [132, 45, 206],
    [139, 49, 199],
    [162, 59, 236],
    [176, 65, 255],
    [126, 88, 126],
    [209, 101, 135],
    [229, 110, 148],
    [126, 53, 77],
    [185, 59, 143],
    [195, 142, 199],
    [210, 185, 211],
    [198, 174, 199],
    [235, 221, 226],
    [200, 187, 190],
    [233, 12, 254],
    [252, 223, 255],
    [227, 228, 250],
    [253, 238, 244],
    [198, 222, 255],
    [173, 223, 255],
    [189, 237, 255],
    [224, 255, 255],
    [194, 223, 255],
    [180, 207, 236],
    [183, 206, 236],
    [82, 243, 255],
    [0, 255, 255],
    [87, 254, 255],
    [80, 235, 236],
    [78, 226, 236],
    [72, 204, 205],
    [67, 198, 219],
    [154, 254, 255],
    [142, 235, 236],
    [120, 199, 199],
    [70, 199, 199],
    [67, 191, 199],
    [119, 191, 199],
    [146, 199, 199],
    [175, 220, 236],
    [59, 156, 156],
    [48, 125, 126],
    [62, 169, 159],
    [130, 202, 250],
    [160, 207, 236],
    [135, 175, 199],
    [130, 202, 255],
    [121, 186, 236],
    [86, 109, 126],
    [102, 152, 255],
    [115, 106, 255],
    [207, 236, 236],
    [175, 199, 199],
    [113, 125, 125],
    [149, 185, 199],
    [94, 118, 126],
    [94, 125, 126],
    [97, 124, 88],
    [52, 135, 129],
    [48, 103, 84],
    [78, 137, 117],
    [37, 65, 23],
    [56, 124, 68],
    [78, 146, 88],
    [52, 114, 53],
    [52, 124, 44],
    [102, 124, 38],
    [67, 124, 23],
    [52, 124, 23],
    [52, 128, 23],
    [74, 160, 44],
    [65, 163, 23],
    [74, 160, 44],
    [139, 179, 129],
    [153, 198, 142],
    [76, 196, 23],
    [108, 196, 23],
    [82, 208, 23],
    [76, 197, 82],
    [84, 197, 113],
    [87, 233, 100],
    [94, 251, 110],
    [100, 233, 134],
    [106, 251, 146],
    [181, 234, 170],
    [195, 253, 184],
    [0, 255, 0],
    [135, 247, 23],
    [95, 251, 23],
    [89, 232, 23],
    [127, 232, 23],
    [138, 251, 23],
    [177, 251, 23],
    [204, 251, 93],
    [188, 233, 84],
    [160, 197, 68],
    [255, 255, 0],
    [255, 252, 23],
    [255, 243, 128],
    [237, 226, 117],
    [237, 218, 116],
    [234, 193, 23],
    [253, 208, 23],
    [251, 185, 23],
    [233, 171, 23],
    [212, 160, 23],
    [199, 163, 23],
    [198, 142, 23],
    [175, 120, 23],
    [173, 169, 110],
    [201, 190, 98],
    [130, 120, 57],
    [251, 177, 23],
    [232, 163, 23],
    [197, 137, 23],
    [248, 116, 49],
    [230, 108, 44],
    [248, 128, 23],
    [248, 114, 23],
    [229, 103, 23],
    [195, 86, 23],
    [195, 88, 23],
    [138, 65, 23],
    [126, 53, 23],
    [126, 34, 23],
    [126, 49, 23],
    [126, 56, 23],
    [127, 82, 23],
    [128, 101, 23],
    [128, 88, 23],
    [127, 70, 44],
    [200, 90, 23],
    [195, 74, 44],
    [229, 91, 60],
    [247, 101, 65],
    [225, 139, 107],
    [248, 129, 88],
    [230, 116, 81],
    [195, 98, 65],
    [196, 116, 81],
    [231, 138, 97],
    [249, 150, 107],
    [238, 154, 77],
    [246, 96, 171],
    [246, 101, 171],
    [228, 94, 157],
    [194, 82, 131],
    [125, 34, 82],
    [231, 116, 113],
    [247, 93, 89],
    [229, 84, 81],
    [194, 70, 65],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::CAPTURED_CONFIG;
    use crate::CONFIG_LEN;

    #[test]
    fn nearest_finds_the_pure_colors() {
        for (c, i) in [
            ([255, 0, 0], 0),
            ([0, 255, 0], 3),
            ([0, 0, 255], 5),
            ([255, 255, 255], 7),
        ] {
            assert_eq!(nearest(c), i);
        }
    }

    #[test]
    fn side_light_touches_only_its_bytes_and_refuses_dead_modes() {
        let before = Config::from_bytes(CAPTURED_CONFIG);
        let side = SideLight {
            mode: SIDE_BREATHING,
            brightness: 5,
            rainbow: true,
            color: [0, 0, 255],
        };
        let mut c = before.clone();
        side.write_to(&mut c).unwrap();
        assert_eq!(SideLight::from_config(&c), side);
        assert_eq!(c.byte(31), 0xFF);
        assert_eq!(c.byte(32), 5);
        for i in (0..CONFIG_LEN).filter(|i| ![28, 29, 31, 32].contains(i)) {
            assert_eq!(c.byte(i), before.byte(i), "byte {i}");
        }
        for mode in [4, 5, 7] {
            assert!(SideLight { mode, ..side }.write_to(&mut c).is_err());
        }
    }

    #[test]
    fn config_round_trip_touches_only_light_bytes() {
        let before = Config::from_bytes(CAPTURED_CONFIG);
        let l = Lighting {
            effect: 12,
            brightness: 4,
            speed: 3,
            rainbow: false,
            color: [1, 2, 3],
        };
        let mut c = before.clone();
        l.write_to(&mut c).unwrap();
        assert_eq!(Lighting::from_config(&c), l);
        for i in (0..CONFIG_LEN).filter(|i| ![1, 2, 3, 5, 6, 7, 8].contains(i)) {
            assert_eq!(c.byte(i), before.byte(i), "byte {i}");
        }
        assert!(Lighting {
            effect: PER_KEY,
            ..l
        }
        .write_to(&mut c)
        .is_err());
        assert!(Lighting {
            brightness: 10,
            ..l
        }
        .write_to(&mut c)
        .is_err());
    }
}
