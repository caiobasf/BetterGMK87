//! Project firmware (V0111 with our patches): VIA command `0x04`, which answers over the cable
//! and the 2.4G receiver. Format in `firmware/README.md`.
//!
//! Switching the screen this way only changes the keyboard's RAM: nothing is written, and on
//! power-cycle it returns to its initial configuration.

use std::time::{Duration, Instant};

use tracing::{trace, warn};

use crate::config::{Config, DisplayMode, CONFIG_LEN};
use crate::error::{Error, Result};
use crate::packet::hex;
use crate::via::{ViaPort, VIA_PACKET};

pub(crate) const COMMAND: u8 = 0x04;
const IDENTIFY: u8 = 0x00;
const SHOW: u8 = 0x01;
const SIGNATURE: &[u8] = b"KS";
const FEATURE_SHOW: u8 = 1;
/// Reading the chip's flash (VIA `0x03`).
const FEATURE_READ_FLASH: u8 = 2;
/// Reading the image memory (`04 1A`/`04 1B`, v5).
const FEATURE_READ_IMAGES: u8 = 16;
const FEATURE_UPLOAD: u8 = 8;
const FEATURE_LIGHTS: u8 = 32;
const FEATURE_VIDEO: u8 = 64;
/// Side LED and rewriting of the system graphics (v7).
const FEATURE_SIDE: u8 = 128;
/// Round trip measured over 2.4G: 5–19 ms. With no response, the keyboard is usually asleep.
const TIMEOUT: Duration = Duration::from_millis(400);

/// What the firmware reports about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub version: u8,
    /// Answered over 2.4G (otherwise, over the cable).
    pub wireless: bool,
    /// Accepts image uploads ([`crate::project_upload`]).
    pub can_upload: bool,
    /// Accepts per-key color and full lighting adjustment ([`crate::lighting`]).
    pub can_light: bool,
    /// Accepts video over the cable ([`crate::video`]).
    pub can_play: bool,
    /// Screen config in use: only mode, counts and delay; the rest is zero.
    pub config: Config,
    /// Changes the side LED right away.
    pub can_side: bool,
    /// Rewrites the system graphics (background and clock).
    pub can_system: bool,
    /// Reads the chip's flash, for the backup.
    pub can_read_flash: bool,
    /// Reads the image memory.
    pub can_read_images: bool,
    /// Features from v8 onward (byte 12); zero in earlier versions.
    pub features2: crate::project_store::Features2,
}

/// Asks who it is. [`Error::NotProjectFirmware`] if the keyboard answered but runs another
/// firmware.
pub fn identify(port: &mut impl ViaPort) -> Result<ProjectInfo> {
    let r = request(port, &[COMMAND, IDENTIFY])?;
    if &r[2..4] != SIGNATURE || r[5] & FEATURE_SHOW == 0 {
        return Err(Error::NotProjectFirmware);
    }
    let mut config = Config::from_bytes([0; CONFIG_LEN]);
    // An unknown mode becomes clock: on the next switch the whole config is sent.
    config.set_display_mode(DisplayMode::from_byte(r[7]).unwrap_or(DisplayMode::Clock));
    config.set_frame_counts(r[8], r[9]);
    // A delay outside the limit is left at zero and is also corrected on the next switch.
    let _ = config.set_frame_delay_ms(u16::from_le_bytes([r[10], r[11]]));
    Ok(ProjectInfo {
        version: r[4],
        wireless: r[6] == 1,
        can_upload: r[5] & FEATURE_UPLOAD != 0,
        can_light: r[5] & FEATURE_LIGHTS != 0,
        can_play: r[5] & FEATURE_VIDEO != 0,
        can_side: r[5] & FEATURE_SIDE != 0,
        can_read_flash: r[5] & FEATURE_READ_FLASH != 0,
        can_read_images: r[5] & FEATURE_READ_IMAGES != 0,
        can_system: r[5] & FEATURE_SIDE != 0 && r[5] & FEATURE_UPLOAD != 0,
        features2: crate::project_store::Features2(if r[4] >= 8 { r[12] } else { 0 }),
        config,
    })
}

/// Shows what `config` describes (mode, counts and delay).
pub fn show(port: &mut impl ViaPort, config: &Config) -> Result<()> {
    let mode = config
        .display_mode()
        .ok_or_else(|| Error::InvalidValue("unknown display mode".into()))?;
    let [lo, hi] = config.frame_delay_ms().to_le_bytes();
    let (a, b) = (config.slot0_frames(), config.slot1_frames());
    let r = request(port, &[COMMAND, SHOW, mode.as_byte(), a, b, lo, hi])?;
    if r[2] != 0 {
        return Err(Error::InvalidValue(format!(
            "the keyboard refused the screen (mode {}, frames {a}/{b})",
            mode.as_byte()
        )));
    }
    Ok(())
}

/// Sends a request and waits for its response, without retrying.
fn request(port: &mut impl ViaPort, args: &[u8]) -> Result<[u8; VIA_PACKET]> {
    let mut packet = [0u8; VIA_PACKET];
    packet[..args.len()].copy_from_slice(args);
    exchange(port, &packet, 2)
}

/// Sends a packet and waits for the response with the same first `key` bytes.
pub(crate) fn exchange(
    port: &mut impl ViaPort,
    packet: &[u8; VIA_PACKET],
    key: usize,
) -> Result<[u8; VIA_PACKET]> {
    trace!(target: "gmk87::usb", "VIA OUT {}", hex(packet));
    port.write(packet)?;
    let deadline = Instant::now() + TIMEOUT;
    let mut other = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let reply = if left.is_zero() {
            None
        } else {
            port.read(left)?
        };
        let Some(reply) = reply else {
            return Err(if other {
                Error::NotProjectFirmware
            } else {
                Error::Timeout {
                    command: COMMAND,
                    pos: 0,
                    timeout: TIMEOUT,
                }
            });
        };
        trace!(target: "gmk87::usb", "VIA IN  {}", hex(&reply));
        match <[u8; VIA_PACKET]>::try_from(reply.as_slice()) {
            Ok(r) if r[..key] == packet[..key] => return Ok(r),
            // "Unhandled command" from the stock firmware, or a response to another program.
            _ => {
                warn!("VIA reply to another request: {}", hex(&reply));
                // Late, but from this firmware: keep waiting for the right one.
                other |= reply.first() != Some(&COMMAND);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        replies: Vec<Vec<u8>>,
        sent: Vec<[u8; VIA_PACKET]>,
    }

    impl Fake {
        fn new(replies: &[&[u8]]) -> Self {
            let full = |r: &&[u8]| {
                let mut v = r.to_vec();
                v.resize(VIA_PACKET, 0);
                v
            };
            Self {
                replies: replies.iter().rev().map(full).collect(),
                sent: Vec::new(),
            }
        }
    }

    impl ViaPort for Fake {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            self.sent.push(*p);
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.replies.pop())
        }
    }

    /// Real keyboard response over the 2.4G receiver (2026-12-16).
    const REAL: [u8; 12] = [4, 0, 0x4B, 0x53, 2, 7, 1, 2, 8, 9, 0x64, 0];

    #[test]
    fn reads_the_real_reply() {
        let info = identify(&mut Fake::new(&[&REAL])).unwrap();
        assert_eq!((info.version, info.wireless), (2, true));
        assert_eq!(info.config.display_mode(), Some(DisplayMode::Slot1));
        assert_eq!(
            (info.config.slot0_frames(), info.config.slot1_frames()),
            (8, 9)
        );
        assert_eq!(info.config.frame_delay_ms(), 100);
    }

    #[test]
    fn other_firmware_and_silence_are_different() {
        let unhandled: &[u8] = &[1, 0, 9];
        assert!(matches!(
            identify(&mut Fake::new(&[unhandled])),
            Err(Error::NotProjectFirmware)
        ));
        // A firmware that merely echoes the packet back is not ours either.
        assert!(matches!(
            identify(&mut Fake::new(&[&[4, 0]])),
            Err(Error::NotProjectFirmware)
        ));
        assert!(matches!(
            identify(&mut Fake::new(&[])),
            Err(Error::Timeout { .. })
        ));
        // A late response from another program does no harm.
        assert!(identify(&mut Fake::new(&[unhandled, &REAL])).is_ok());
    }

    #[test]
    fn show_sends_the_exact_packet() {
        let config = identify(&mut Fake::new(&[&REAL])).unwrap().config;
        let mut fake = Fake::new(&[&[4, 1, 0]]);
        show(&mut fake, &config).unwrap();
        assert_eq!(fake.sent.len(), 1);
        assert_eq!(fake.sent[0][..8], [4, 1, 2, 8, 9, 0x64, 0, 0]);
        assert!(matches!(
            show(&mut Fake::new(&[&[4, 1, 1]]), &config),
            Err(Error::InvalidValue(_))
        ));
    }
}
