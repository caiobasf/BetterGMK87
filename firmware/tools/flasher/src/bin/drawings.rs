//! Copies the keyboard's original system images (clock, battery, connection and boot animation).
//! Read-only.
//!
//! usage: drawings NEW_FOLDER     (the folder is created; use backup/, which is kept out of git)
//!
//! Needs the cable and project firmware v5. Leave the screen on an image, not on the clock, and do
//! not use the keys during the copy: if the screen redraws something midway, that chunk is re-read.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use flasher::chip_copy::ViaPort;
use flasher::drawings::{identify, read_images, BOOT_ANIMATION, SYSTEM};

struct Cable(hidapi::HidDevice);

impl ViaPort for Cable {
    fn send(&mut self, p: &[u8; 32]) -> Result<(), String> {
        let mut b = [0; 33]; // byte 0 = report ID, which the interface doesn't use
        b[1..].copy_from_slice(p);
        self.0.write(&b).map(|_| ()).map_err(|e| e.to_string())
    }

    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut r = [0; 64];
        let n = self
            .0
            .read_timeout(&mut r, timeout.as_millis() as i32)
            .map_err(|e| e.to_string())?;
        Ok((n > 0).then(|| r[..n].to_vec()))
    }
}

fn progress_bar(name: &str, total: usize) -> impl FnMut(usize) + '_ {
    let mut last = usize::MAX;
    move |n| {
        let pct = n * 100 / total;
        if pct != last {
            last = pct;
            print!("\r{name}: {}%  ", pct.min(100));
            let _ = std::io::stdout().flush();
        }
    }
}

/// Each hour digit starts with its position on the screen (x0, y0 and the end, which is
/// exclusive) and is 32×56 pixels.
fn digits_in_place(system: &[u8]) -> bool {
    (0..10).all(|i| {
        let c = &system[0x1_EDB0 + i * 0xE08..];
        let v = |k: usize| i32::from(u16::from_be_bytes([c[k], c[k + 1]]));
        (v(4) - v(0), v(6) - v(2)) == (32, 56)
    })
}

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .ok_or("usage: drawings NEW_FOLDER")?;
    let folder = Path::new(&folder);
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let info = api
        .device_list()
        .find(|d| (d.vendor_id(), d.product_id(), d.usage_page()) == (0x320F, 0x5055, 0xFF60))
        .ok_or("keyboard not found on the cable")?;
    let mut cable = Cable(info.open_device(&api).map_err(|e| e.to_string())?);
    println!("project firmware v{}", identify(&mut cable)?);
    std::fs::create_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // Most important first.
    for (name, range) in [("system", SYSTEM), ("boot_animation", BOOT_ANIMATION)] {
        let (start, total) = (range.start, range.len());
        let d = read_images(&mut cable, range, progress_bar(name, total))?;
        let p = folder.join(format!("{name}_{start:06x}.bin"));
        std::fs::write(&p, &d).map_err(|e| e.to_string())?;
        println!(
            "\rsaved: {} ({total} bytes, CRC32 {:#010X})",
            p.display(),
            flasher::crc32(&d)
        );
        if name == "system" {
            println!(
                "clock digits: {}",
                if digits_in_place(&d) {
                    "where the V0111 map says"
                } else {
                    "NOT where the map says; the copy is valid, the map is not"
                }
            );
        }
    }
    println!("copy complete; each region was read twice and checked by CRC");
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("\nERROR: {e}");
        std::process::exit(1);
    }
}
