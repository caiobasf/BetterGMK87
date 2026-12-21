//! Asks the keyboard for its firmware version and CRC32. **Read-only**: sends a single packet, the
//! same one as the "Get Fw Version" menu of the official updater, and never retries without a
//! response.
//!
//! Without `--send`, it only shows the interface it found.

use std::time::{Duration, Instant};

const VID: u16 = 0x320F;
const PID_CABLE: u16 = 0x5055;
const USAGE_PAGE_FW: u16 = 0xFFEF;
const REPORT_ID: u8 = 0x05;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x} ")).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = hidapi::HidApi::new()?;
    let info = api
        .device_list()
        .find(|d| {
            d.vendor_id() == VID && d.product_id() == PID_CABLE && d.usage_page() == USAGE_PAGE_FW
        })
        .ok_or("FFEF interface not found; connect the keyboard with the cable")?;
    println!(
        "{} · USB revision {:04x} · interface {}",
        info.product_string().unwrap_or("-"),
        info.release_number(),
        info.interface_number()
    );
    let dev = info.open_device(&api)?;
    let mut desc = [0u8; 4096];
    let n = dev.get_report_descriptor(&mut desc)?;
    println!("descriptor: {}", hex(&desc[..n]));
    if std::env::args().nth(1).as_deref() != Some("--send") {
        println!("nothing sent (use --send)");
        return Ok(());
    }

    let mut packet = [0xFFu8; 64];
    packet[..4].copy_from_slice(&[REPORT_ID, 0x01, 0x00, 0x00]);
    println!("OUT {}", hex(&packet[..12]));
    dev.write(&packet)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let mut r = [0u8; 64];
        let n = dev.read_timeout(&mut r, 500)?;
        if n == 0 {
            continue;
        }
        println!("IN  {}", hex(&r[..n]));
        if n >= 12 && r[..4] == [REPORT_ID, 0x01, 0x08, 0x00] {
            let u = |i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
            println!("version 0x{:08x} · CRC32 0x{:08X}", u(4), u(8));
            return Ok(());
        }
    }
    Err("no response in 3 s; do not retry".into())
}
