//! Copies the V0105 and the chip's entire flash, with the keyboard on the cable and running the
//! test image. Read-only.
//!
//! usage: chip_copy NEW_FOLDER     (the folder is created; use backup/, which is kept out of git)

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use flasher::chip_copy::{identify, read_firmware, read_flash, ViaPort};
use flasher::CRC_V0105;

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

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .ok_or("usage: chip_copy NEW_FOLDER")?;
    let folder = Path::new(&folder);
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let info = api
        .device_list()
        .find(|d| (d.vendor_id(), d.product_id(), d.usage_page()) == (0x320F, 0x5055, 0xFF60))
        .ok_or("keyboard not found on the cable")?;
    println!("keyboard: USB revision {:04x}", info.release_number());
    if info.release_number() == 0x0105 {
        return Err("the keyboard is running the V0105, which does not allow the copy".into());
    }
    let mut cable = Cable(info.open_device(&api).map_err(|e| e.to_string())?);
    println!("test image, version {}", identify(&mut cable)?);
    std::fs::create_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let save = |name: &str, d: &[u8]| {
        let p = folder.join(name);
        std::fs::write(&p, d).map_err(|e| e.to_string())?;
        println!("\rsaved: {} ({} bytes)", p.display(), d.len());
        Ok::<_, String>(())
    };

    // Most important first.
    let mut found = false;
    for bank in [0, 0x4_0000] {
        match read_firmware(&mut cable, bank, progress_bar("firmware", 0x2_2000)) {
            Ok((img, crc)) => {
                found |= crc == CRC_V0105;
                let name = if crc == CRC_V0105 {
                    "gmk87_v0105.bin".into()
                } else {
                    format!("bank_{bank:05x}_{crc:08X}.bin")
                };
                save(&name, &img)?;
            }
            Err(e) => println!("\rbank {bank:#x}: {e}"),
        }
    }
    save(
        "flash_1mb.bin",
        &read_flash(
            &mut cable,
            0,
            0x10_0000,
            progress_bar("whole flash", 0x10_0000),
        )?,
    )?;
    if !found {
        return Err(
            "the V0105 was NOT found. Do not power off the keyboard: there may be no way back"
                .into(),
        );
    }
    println!("V0105 copied and verified: CRC32 {CRC_V0105:#010X}");
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("\nERROR: {e}");
        std::process::exit(1);
    }
}
