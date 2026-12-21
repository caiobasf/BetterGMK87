//! Reads the chip's flash through the VIA `0x03` command of the test image. Read-only.

use std::time::Duration;

/// VIA channel: 32-byte packets, no report ID.
pub trait ViaPort {
    fn send(&mut self, p: &[u8; 32]) -> Result<(), String>;
    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, String>;
}

fn ask(port: &mut impl ViaPort, request: &[u8], check: usize) -> Result<Vec<u8>, String> {
    let mut p = [0; 32];
    p[..request.len()].copy_from_slice(request);
    port.send(&p)?;
    let r = port
        .receive(Duration::from_secs(1))?
        .ok_or(format!("no response to request {request:02x?}"))?;
    if r.len() < 32 || r[..check] != request[..check] {
        return Err(format!("unexpected response to {request:02x?}: {r:02x?}"));
    }
    Ok(r)
}

/// Asks whether this is the project firmware (VIA `04 00`) and returns its version.
pub fn identify(port: &mut impl ViaPort) -> Result<u8, String> {
    let r = ask(port, &[4, 0], 2)?;
    if &r[2..4] != b"KS" || r[5] & 2 == 0 {
        return Err("the keyboard is not running the test image".into());
    }
    Ok(r[4])
}

pub fn read_flash(
    port: &mut impl ViaPort,
    start: usize,
    size: usize,
    mut progress: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    let mut v = Vec::with_capacity(size);
    while v.len() < size {
        let n = 27.min(size - v.len());
        let e = ((start + v.len()) as u32).to_be_bytes();
        let r = ask(port, &[3, e[1], e[2], e[3], n as u8], 5)?;
        v.extend_from_slice(&r[5..5 + n]);
        progress(v.len());
    }
    Ok(v)
}

/// Reads the firmware stored in `bank`, including the active marker, and checks size and CRC32.
pub fn read_firmware(
    port: &mut impl ViaPort,
    bank: usize,
    progress: impl FnMut(usize),
) -> Result<(Vec<u8>, u32), String> {
    let c = read_flash(port, bank + 0x18, 12, |_| {})?;
    let size = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
    if &c[9..12] != b"NLT" || !(0x1_0000..=0x3_F000).contains(&size) {
        return Err(format!("no firmware at {bank:#x}"));
    }
    let mut img = read_flash(port, bank, size, progress)?;
    img[0x20] = 0x4B;
    let crc = crate::check_image(&img)?;
    Ok((img, crc))
}
