//! Project firmware v8 requests (`firmware/README.md`, "Version 8"): settings saved on the
//! keyboard, wireless time sync and the state of the firmware banks. Over the cable or 2.4G.
//!
//! Response byte 4: `0` done, `1` refused, `3` written but not verified.

use chrono::NaiveDateTime;

use crate::config::{Config, CONFIG_LEN};
use crate::error::{Error, Result};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, VIA_PACKET};

const SAVE: u8 = 0x23;
const SAVED: u8 = 0x24;
const ERASE: u8 = 0x25;
const TIME: u8 = 0x26;
const BANKS: u8 = 0x27;
const BATTERY: u8 = 0x28;

/// v8 features, in byte 12 of the response to `04 00`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Features2(pub u8);

impl Features2 {
    /// Rolls back to any intact firmware in the other bank (updating without the V0105).
    pub fn ab(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn save(self) -> bool {
        self.0 & 2 != 0
    }
    pub fn time(self) -> bool {
        self.0 & 4 != 0
    }
    /// Macros and layers read and written in RAM (and saved with the settings).
    pub fn macros(self) -> bool {
        self.0 & 8 != 0
    }
    pub fn banks(self) -> bool {
        self.0 & 16 != 0
    }
    /// Battery level and charging state (v9, `04 28`).
    pub fn battery(self) -> bool {
        self.0 & 32 != 0
    }
}

/// Battery as the firmware sees it: the same variables it uses to draw the icon on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// 0 to 100.
    pub percent: u8,
    pub charge: Charge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Discharging,
    Charging,
    Full,
}

fn request(port: &mut impl ViaPort, args: &[u8]) -> Result<[u8; VIA_PACKET]> {
    let mut p = [0u8; VIA_PACKET];
    p[..args.len()].copy_from_slice(args);
    let r = exchange(port, &p, 2)?;
    match r[4] {
        0 => Ok(r),
        3 => Err(Error::Checksum(
            "the keyboard wrote it, but the verification failed".into(),
        )),
        s => Err(Error::InvalidValue(format!(
            "the keyboard refused request 0x{:02x} ({s})",
            args[1]
        ))),
    }
}

/// Result of saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub sequence: u32,
    /// Was already saved identically: nothing was written.
    pub unchanged: bool,
}

/// Writes to the keyboard the settings that are in RAM (config, per-key color, layers and macros).
pub fn save(port: &mut impl ViaPort) -> Result<Saved> {
    let r = request(port, &[COMMAND, SAVE, b'S', b'A', b'V'])?;
    Ok(Saved {
        sequence: u32::from_le_bytes([r[5], r[6], r[7], r[8]]),
        unchanged: r[9] == 1,
    })
}

/// What is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedState {
    /// `None` if nothing is saved.
    pub sector: Option<u8>,
    pub sequence: u32,
    /// The keyboard's RAM matches what is saved.
    pub matches: bool,
}

pub fn saved_state(port: &mut impl ViaPort) -> Result<SavedState> {
    let r = request(port, &[COMMAND, SAVED])?;
    Ok(SavedState {
        sector: (r[5] != 0).then_some(r[5]),
        sequence: u32::from_le_bytes([r[6], r[7], r[8], r[9]]),
        matches: r[13] == 1,
    })
}

/// Erases what is saved; after a power-cycle, the earlier defaults apply.
pub fn erase_saved(port: &mut impl ViaPort) -> Result<()> {
    request(port, &[COMMAND, ERASE, b'A', b'P', b'G']).map(|_| ())
}

/// Sets the keyboard clock (cable or 2.4G).
pub fn set_time(port: &mut impl ViaPort, now: &NaiveDateTime) -> Result<()> {
    let mut c = Config::from_bytes([0; CONFIG_LEN]);
    c.set_datetime(now);
    let t = c.datetime_raw();
    let mut args = vec![COMMAND, TIME];
    args.extend_from_slice(&t);
    request(port, &args).map(|_| ())
}

/// State of the two firmware banks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Banks {
    /// This image is the active one.
    pub active: bool,
    /// This image has already been confirmed (it stays after a power-cycle).
    pub confirmed: bool,
    /// There is an intact firmware in the other bank (where a rollback would go).
    pub other_valid: bool,
    pub other_active: bool,
    /// Bank of this image: `0` or `0x40000`.
    pub bank: usize,
    pub crc: u32,
    /// `None` if the other bank has no intact firmware.
    pub other_crc: Option<u32>,
}

impl Banks {
    /// Another firmware can be flashed now: this image is the active one and has been confirmed
    /// (or there is nothing in the other bank to protect). An image on trial would report
    /// "success" without writing.
    pub fn can_update(&self) -> bool {
        self.active && (self.confirmed || !self.other_valid)
    }

    /// New image on trial: it reactivated the previous one itself, which returns on power-off;
    /// awaiting confirmation.
    pub fn testing(&self) -> bool {
        !self.active && self.other_active && self.other_valid
    }
}

pub fn banks(port: &mut impl ViaPort) -> Result<Banks> {
    let mut p = [0u8; VIA_PACKET];
    p[..2].copy_from_slice(&[COMMAND, BANKS]);
    let r = exchange(port, &p, 2)?;
    let word = |i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
    let other = word(11);
    Ok(Banks {
        active: r[5] & 1 != 0,
        confirmed: r[5] & 2 != 0,
        other_valid: r[5] & 4 != 0,
        other_active: r[5] & 8 != 0,
        bank: usize::from(r[6]) << 16,
        crc: word(7),
        other_crc: (r[5] & 4 != 0).then_some(other),
    })
}

/// Reads the battery (v9). Read-only.
pub fn battery(port: &mut impl ViaPort) -> Result<Battery> {
    let r = request(port, &[COMMAND, BATTERY])?;
    let charge = match r[6] {
        1 => Charge::Charging,
        2 => Charge::Full,
        _ => Charge::Discharging,
    };
    Ok(Battery {
        percent: r[5].min(100),
        charge,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct One(Vec<u8>, Vec<[u8; VIA_PACKET]>);

    impl ViaPort for One {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            self.1.push(*p);
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            let mut r = self.0.clone();
            r.resize(VIA_PACKET, 0);
            Ok(Some(r))
        }
    }

    #[test]
    fn bank_states_after_install_and_confirm() {
        // After writing and before confirming: 0C; confirmed: 07 (firmware/README.md).
        let reply = |s: u8| {
            let mut r = vec![4, 0x27, 0, 0, 0, s, 4];
            r.extend(0x2EE7_8D02u32.to_le_bytes());
            r.extend(0x7A1B_C5FCu32.to_le_bytes());
            r
        };
        let b = banks(&mut One(reply(0x07), Vec::new())).unwrap();
        assert!(b.can_update() && !b.testing());
        assert_eq!(
            (b.bank, b.crc, b.other_crc),
            (0x4_0000, 0x2EE7_8D02, Some(0x7A1B_C5FC))
        );
        // 0C: on trial, the previous one is active and returns on power-off.
        let b = banks(&mut One(reply(0x0C), Vec::new())).unwrap();
        assert!(b.testing() && !b.can_update());
    }

    #[test]
    fn battery_reads_level_and_charge() {
        let mut port = One(vec![4, 0x28, 0, 0, 0, 87, 1], Vec::new());
        let b = battery(&mut port).unwrap();
        assert_eq!(
            b,
            Battery {
                percent: 87,
                charge: Charge::Charging
            }
        );
        assert_eq!(port.1[0][..2], [4, 0x28]);
        // An out-of-range value does not exceed 100.
        let b = battery(&mut One(vec![4, 0x28, 0, 0, 0, 200, 2], Vec::new())).unwrap();
        assert_eq!(
            b,
            Battery {
                percent: 100,
                charge: Charge::Full
            }
        );
    }

    #[test]
    fn time_goes_in_bcd_with_sunday_zero() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 20)
            .unwrap()
            .and_hms_opt(21, 47, 5)
            .unwrap();
        let mut port = One(vec![4, 0x26, 0, 0, 0], Vec::new());
        set_time(&mut port, &now).unwrap();
        assert_eq!(
            &port.1[0][..9],
            &[4, 0x26, 0x05, 0x47, 0x21, 0, 0x20, 0x12, 0x26]
        );
        let mut refused = One(vec![4, 0x26, 0, 0, 1], Vec::new());
        assert!(set_time(&mut refused, &now).is_err());
    }

    #[test]
    fn save_reports_unchanged_and_unverified() {
        let ok = vec![4, 0x23, 0, 0, 0, 9, 0, 0, 0, 1];
        let s = save(&mut One(ok, Vec::new())).unwrap();
        assert_eq!((s.sequence, s.unchanged), (9, true));
        let bad = vec![4, 0x23, 0, 0, 3];
        assert!(matches!(
            save(&mut One(bad, Vec::new())),
            Err(Error::Checksum(_))
        ));
    }
}

/// Macros: 16, in a 512-byte buffer, separated by `0`. Plain text goes as ASCII; the actions
/// (press, release, wait) start with `1` and are stored as they are.
pub mod macros {
    use super::*;

    pub const COUNT: usize = 16;
    pub const BUFFER: usize = 512;
    const WRITE: u8 = 0x0F;
    const PIECE: usize = 28;

    /// A piece of a macro.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Part {
        Text(String),
        /// Raw VIA action (starts with `1`).
        Action(Vec<u8>),
    }

    /// Splits the buffer into macros (always [`COUNT`], empty ones at the end).
    pub fn decode(buffer: &[u8]) -> Vec<Vec<Part>> {
        let mut out = Vec::new();
        let mut cur: Vec<Part> = Vec::new();
        let mut i = 0;
        while i < buffer.len() && out.len() < COUNT {
            match buffer[i] {
                0 => {
                    out.push(std::mem::take(&mut cur));
                    i += 1;
                }
                1 => {
                    // Prefix, action code and the rest: 1 key byte (1–3), 2 bytes (5–7) or
                    // numbers up to '|' (4, wait).
                    let code = buffer.get(i + 1).copied().unwrap_or(0);
                    let len = match code {
                        1..=3 => 3,
                        5..=7 => 4,
                        4 => buffer[i..]
                            .iter()
                            .position(|&b| b == b'|' || b == 0)
                            .map_or(buffer.len() - i, |p| p + 1),
                        _ => 2,
                    }
                    .min(buffer.len() - i);
                    cur.push(Part::Action(buffer[i..i + len].to_vec()));
                    i += len;
                }
                b => {
                    let c = char::from(b);
                    match cur.last_mut() {
                        Some(Part::Text(t)) => t.push(c),
                        _ => cur.push(Part::Text(c.to_string())),
                    }
                    i += 1;
                }
            }
        }
        out.resize(COUNT, Vec::new());
        out
    }

    /// Joins the macros into a buffer. Only visible ASCII, Enter and Tab in the text.
    pub fn encode(macros: &[Vec<Part>]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for m in macros.iter().take(COUNT) {
            for part in m {
                match part {
                    Part::Text(t) => {
                        for c in t.chars() {
                            if !(c.is_ascii_graphic() || c == ' ' || c == '\n' || c == '\t') {
                                return Err(Error::InvalidValue(format!(
                                    "macros only accept unaccented letters and keyboard symbols (\"{c}\")"
                                )));
                            }
                            out.push(c as u8);
                        }
                    }
                    Part::Action(a) => out.extend_from_slice(a),
                }
            }
            out.push(0);
        }
        if out.len() > BUFFER {
            return Err(Error::InvalidValue(format!(
                "macros exceed {BUFFER} bytes ({})",
                out.len()
            )));
        }
        out.resize(BUFFER, 0);
        Ok(out)
    }

    /// Writes the macro buffer to the keyboard's RAM (v8, VIA `0x0F`). To save permanently, use
    /// [`save`].
    pub fn write(port: &mut impl ViaPort, buffer: &[u8]) -> Result<()> {
        if buffer.len() > BUFFER {
            return Err(Error::InvalidValue("macro buffer too large".into()));
        }
        for (k, chunk) in buffer.chunks(PIECE).enumerate() {
            let [hi, lo] = ((k * PIECE) as u16).to_be_bytes();
            let mut p = [0u8; VIA_PACKET];
            p[..4].copy_from_slice(&[WRITE, hi, lo, chunk.len() as u8]);
            p[4..4 + chunk.len()].copy_from_slice(chunk);
            exchange(port, &p, 4)?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn text_and_actions_round_trip() {
            let mut buf = b"hello\n".to_vec();
            buf.push(0);
            buf.extend_from_slice(&[1, 2, 0xE0, b'c', 1, 3, 0xE0, 0]);
            buf.extend_from_slice(&[1, 4, b'1', b'0', b'0', b'|', b'x', 0]);
            buf.resize(BUFFER, 0);
            let m = decode(&buf);
            assert_eq!(m.len(), COUNT);
            assert_eq!(m[0], vec![Part::Text("hello\n".into())]);
            assert_eq!(m[1][0], Part::Action(vec![1, 2, 0xE0]));
            assert_eq!(m[1][1], Part::Text("c".into()));
            assert_eq!(m[2][0], Part::Action(b"\x01\x04100|".to_vec()));
            assert_eq!(encode(&m).unwrap(), buf);
            assert!(encode(&[vec![Part::Text("\u{e7}".into())]]).is_err());
            assert!(encode(&[vec![Part::Text("a".repeat(600))]]).is_err());
        }
    }
}
