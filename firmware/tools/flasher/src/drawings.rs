//! Reads the image memory (8 MB) through the `04 1A`/`04 1B` commands of project firmware v5.
//! Read-only: no request made here erases or writes.

use std::time::{Duration, Instant};

use crate::chip_copy::ViaPort;

/// System images: background, clock, battery, connection and lock icons.
pub const SYSTEM: std::ops::Range<usize> = 0..0x4_0000;
/// Boot animation.
pub const BOOT_ANIMATION: std::ops::Range<usize> = 0x4_0000..0x26_0000;

const REGION: usize = 64_800;
const PIECE: usize = 27;
const UNIT: usize = 0x1000;
/// How much of each region is actually used: a multiple of 4 KB.
const STEP: usize = 15 * UNIT;
const ATTEMPTS: usize = 5;

/// Sends a request until its response arrives. Every request used here is safe to repeat.
fn ask(port: &mut impl ViaPort, request: [u8; 4]) -> Result<Vec<u8>, String> {
    let mut p = [0; 32];
    p[..4].copy_from_slice(&request);
    for _ in 0..ATTEMPTS {
        port.send(&p)?;
        let deadline = Instant::now() + Duration::from_millis(400);
        while let Some(r) = port.receive(deadline.saturating_duration_since(Instant::now()))? {
            if r.len() >= 32 && r[..4] == request {
                return Ok(r);
            }
        }
        // No response: discard anything that arrives late before retrying.
        while port.receive(Duration::from_millis(30))?.is_some() {}
    }
    Err(format!("no response to request {request:02x?}"))
}

/// Retries while the keyboard reports that the memory is busy.
fn ask_when_free(port: &mut impl ViaPort, request: [u8; 4]) -> Result<Vec<u8>, String> {
    for _ in 0..500 {
        let r = ask(port, request)?;
        match r[4] {
            0 => return Ok(r),
            2 => std::thread::sleep(Duration::from_millis(2)),
            _ => return Err(format!("the keyboard refused {request:02x?}")),
        }
    }
    Err("the image memory stayed busy".into())
}

fn ram_crc(port: &mut impl ViaPort) -> Result<u32, String> {
    let r = ask_when_free(port, [4, 0x12, 0, 0])?;
    Ok(u32::from_le_bytes([r[5], r[6], r[7], r[8]]))
}

/// Loads a region into the keyboard's RAM and waits for it to finish.
fn fetch(port: &mut impl ViaPort, start: usize) -> Result<u32, String> {
    let [lo, hi] = ((start / UNIT) as u16).to_le_bytes();
    ask_when_free(port, [4, 0x1A, lo, hi])?;
    ask_when_free(port, [4, 0x14, 0, 0])?;
    ram_crc(port)
}

/// A 64,800-byte region, read twice from memory and checked by CRC both times.
fn read_region(
    port: &mut impl ViaPort,
    start: usize,
    progress: &mut impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    for _ in 0..ATTEMPTS {
        let before = fetch(port, start)?;
        let mut v = Vec::with_capacity(REGION);
        for i in 0..REGION / PIECE {
            let [lo, hi] = (i as u16).to_le_bytes();
            v.extend_from_slice(&ask_when_free(port, [4, 0x1B, lo, hi])?[5..5 + PIECE]);
            progress(start + v.len());
        }
        // If the screen redrew something midway, or a read went wrong, the values won't match.
        if crate::crc32(&v) == before && fetch(port, start)? == before {
            return Ok(v);
        }
    }
    Err(format!("region {start:#x} does not match"))
}

/// Asks whether this is the project firmware with image-memory reads; returns the version.
pub fn identify(port: &mut impl ViaPort) -> Result<u8, String> {
    // The response uses bytes 2 and 3, so it doesn't go through `ask`'s validation.
    let mut p = [0; 32];
    p[0] = 4;
    port.send(&p)?;
    let r = port
        .receive(Duration::from_secs(1))?
        .ok_or("the keyboard did not answer")?;
    if r.len() < 32 || r[..4] != *b"\x04\x00KS" {
        return Err("the keyboard is not running the project firmware".into());
    }
    if r[5] & 16 == 0 {
        return Err(format!(
            "project firmware v{} cannot read the image memory: it needs v5",
            r[4]
        ));
    }
    Ok(r[4])
}

/// Reads `range` (start is a multiple of 4 KB). The animation is paused during the read.
pub fn read_images(
    port: &mut impl ViaPort,
    range: std::ops::Range<usize>,
    mut progress: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    assert!(range.start.is_multiple_of(UNIT) && range.end <= BOOT_ANIMATION.end);
    ask_when_free(port, [4, 0x10, 0, 0])?;
    let mut le = || {
        let mut v = Vec::with_capacity(range.len());
        while v.len() < range.len() {
            let t = read_region(port, range.start + v.len(), &mut |end| {
                progress((end - range.start).min(range.len()))
            })?;
            v.extend_from_slice(&t[..STEP.min(range.len() - v.len())]);
        }
        Ok(v)
    };
    let r = le();
    // Always finish it; if that fails, the screen resumes on its own after 10 s.
    let _ = ask_when_free(port, [4, 0x17, 0, 0]);
    r
}
