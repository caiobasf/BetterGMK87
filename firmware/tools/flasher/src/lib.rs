//! Firmware upload over the `FFEF` interface, in the format and at the pace of the official
//! updater: one packet at a time, the next only after the echo, no retries. The simulator uses
//! this same code.

pub mod chip_copy;
pub mod drawings;

use std::time::Duration;

pub const REPORT_ID: u8 = 0x05;
/// The project's keyboard firmware.
pub const CRC_V0105: u32 = 0x7A1B_C5FC;
/// Stock V0111: erases the V0105 at power-up.
pub const CRC_V0111: u32 = 0xB890_4DD7;

/// Channel to the keyboard: 64-byte packets, with the report ID.
pub trait Port {
    fn send(&mut self, p: &[u8; 64]) -> Result<(), String>;
    /// `None` = nothing arrived in time.
    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, String>;
}

pub fn crc32(d: &[u8]) -> u32 {
    d.iter().fold(u32::MAX, |c, &x| {
        (0..8).fold(c ^ u32::from(x), |c, _| {
            c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

fn crc16(d: &[u8]) -> u16 {
    d.iter().fold(u16::MAX, |c, &x| {
        (0..8).fold(c ^ u16::from(x), |c, _| {
            c >> 1 ^ (0xA001 & (c & 1).wrapping_neg())
        })
    })
}

/// Validates the image's internal structure and returns its CRC32.
pub fn check_image(img: &[u8]) -> Result<u32, String> {
    if !(0x1_0000..=0x3_0000).contains(&img.len()) || img.len() % 16 != 4 {
        return Err(format!("unexpected size: {:#x}", img.len()));
    }
    let u = |i: usize| u32::from_le_bytes([img[i], img[i + 1], img[i + 2], img[i + 3]]);
    if &img[0x20..0x24] != b"KNLT" || u(0x18) as usize != img.len() {
        return Err("not a firmware image for this keyboard".into());
    }
    let crc = crc32(&img[..img.len() - 4]);
    if crc != u(img.len() - 4) {
        return Err("image CRC32 mismatch: corrupted file".into());
    }
    Ok(crc)
}

/// Packets the official updater sends for this image.
pub fn packets(img: &[u8]) -> Vec<[u8; 64]> {
    let build = |data: &[u8]| {
        let mut p = [0xFF; 64];
        p[..4].copy_from_slice(&[REPORT_ID, 2, data.len() as u8, 0]);
        p[4..4 + data.len()].copy_from_slice(data);
        p
    };
    let blocks: Vec<Vec<u8>> = img
        .chunks(16)
        .enumerate()
        .map(|(i, b)| {
            let mut v = (i as u16).to_le_bytes().to_vec();
            v.extend_from_slice(b);
            v.resize(18, 0xFF);
            v.extend(crc16(&v).to_le_bytes());
            v
        })
        .collect();
    let last = (blocks.len() - 1) as u16;
    let [a, b] = last.to_le_bytes();
    let [c, d] = 0u16.wrapping_sub(last).to_le_bytes();
    let mut v = vec![build(&[0x01, 0xFF])];
    v.extend(blocks.chunks(3).map(|g| build(&g.concat())));
    v.push(build(&[0x02, 0xFF, a, b, c, d]));
    v
}

/// Asks for the CRC32 of the firmware in use (read-only).
pub fn keyboard_crc(port: &mut impl Port) -> Result<u32, String> {
    let mut p = [0xFF; 64];
    p[..4].copy_from_slice(&[REPORT_ID, 1, 0, 0]);
    port.send(&p)?;
    let r = port
        .receive(Duration::from_secs(3))?
        .ok_or("the keyboard did not answer the version query")?;
    if r.len() < 12 || r[..4] != [REPORT_ID, 1, 8, 0] {
        return Err(format!("unexpected response to the query: {r:02x?}"));
    }
    Ok(u32::from_le_bytes([r[8], r[9], r[10], r[11]]))
}

fn reason(code: u8) -> &'static str {
    match code {
        1 => "packet out of order",
        3 => "CRC of a packet",
        4 => "header write",
        7 => "CRC of the whole image",
        9 => "packet size",
        10 => "image header",
        11 => "image size",
        13 => "timeout",
        _ => "unknown reason",
    }
}

/// Sends the image. `Ok` only if the keyboard reports success; on any failure, stops immediately.
pub fn send_image(
    port: &mut impl Port,
    img: &[u8],
    mut progress: impl FnMut(usize, usize),
) -> Result<(), String> {
    check_image(img)?;
    let all = packets(img);
    let end = all.len() - 1;
    for (i, p) in all.iter().enumerate() {
        port.send(p).map_err(|e| format!("packet {i}: {e}"))?;
        // The first prepares the write and the last verifies everything.
        let timeout = Duration::from_secs(if i == 0 || i == end { 15 } else { 3 });
        let r = port
            .receive(timeout)
            .map_err(|e| format!("packet {i}: {e}"))?
            .ok_or(format!(
                "packet {i} of {end}: the keyboard stopped responding"
            ))?;
        if r.len() >= 7 && r[..6] == [REPORT_ID, 2, 3, 0, 6, 0xFF] {
            return match r[6] {
                0 if i == end => Ok(()),
                c => Err(format!(
                    "the keyboard refused at packet {i}: {} ({c})",
                    reason(c)
                )),
            };
        }
        // Only the start: the firmware changes one byte (the marker) in the echo of one of the packets.
        if r.len() < 6 || r[..6] != p[..6] || i == end {
            return Err(format!("packet {i}: unexpected response {r:02x?}"));
        }
        progress(i + 1, all.len());
    }
    unreachable!("the last packet always ends the loop")
}
