//! Flashes a firmware onto the keyboard over the cable. **Can brick the keyboard** (firmware/README.md).
//!
//! flasher IMAGE.bin                 checks the image and the keyboard; sends nothing
//! flasher IMAGE.bin --flash CRC32   flashes, after checking everything and asking for confirmation
//!
//! Do not run with `--flash` without the keyboard owner's explicit OK for that specific flash.

use std::io::Write;
use std::time::Duration;

use flasher::{check_image, keyboard_crc, send_image, Port, CRC_V0105, CRC_V0111};

const VID: u16 = 0x320F;
const PID_CABLE: u16 = 0x5055;
const USAGE_PAGE: u16 = 0xFFEF;
const USB_REVISION: u16 = 0x0105;

struct Cable(hidapi::HidDevice);

impl Port for Cable {
    fn send(&mut self, p: &[u8; 64]) -> Result<(), String> {
        match self.0.write(p) {
            Ok(64) => Ok(()),
            Ok(n) => Err(format!("only {n} bytes sent")),
            Err(e) => Err(e.to_string()),
        }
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

/// The app talks to the keyboard over another interface and could interfere.
fn app_open() -> Result<bool, String> {
    let s = std::process::Command::new("tasklist")
        .args(["/fo", "csv", "/nh"])
        .output()
        .map_err(|e| format!("could not check whether the app is open: {e}"))?;
    let running = String::from_utf8_lossy(&s.stdout).to_lowercase();
    // The second name is the app up to 0.1.0.
    Ok(["bettergmk87.exe", "gmk87-claude.exe"]
        .iter()
        .any(|name| running.contains(name)))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (file, requested) = match args.as_slice() {
        [a] => (a, None),
        [a, g, crc] if g == "--flash" => {
            let crc = crc.trim_start_matches("0x");
            (
                a,
                Some(u32::from_str_radix(crc, 16).map_err(|_| "invalid CRC32")?),
            )
        }
        _ => return Err("usage: flasher IMAGE.bin [--flash IMAGE_CRC32]".into()),
    };
    let img = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let crc = check_image(&img)?;
    println!("image: {:#x} bytes, CRC32 {crc:#010X}, intact", img.len());
    if crc == CRC_V0111 {
        return Err(
            "this is the stock V0111: it erases the V0105 at power-up, with no way back".into(),
        );
    }

    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let found: Vec<_> = api
        .device_list()
        .filter(|d| (d.vendor_id(), d.product_id(), d.usage_page()) == (VID, PID_CABLE, USAGE_PAGE))
        .collect();
    let [info] = found[..] else {
        return Err(format!(
            "expected one keyboard on the cable, found {}",
            found.len()
        ));
    };
    println!("keyboard: USB revision {:04x}", info.release_number());
    if info.release_number() != USB_REVISION {
        return Err("only flashes a keyboard running the V0105".into());
    }
    if app_open()? {
        println!("warning: the BetterGMK87 app is open; it must be closed to flash");
    }
    let Some(requested) = requested else {
        println!("nothing sent (to flash: --flash {crc:08X})");
        return Ok(());
    };

    if requested != crc {
        return Err("the CRC32 given is not this image's".into());
    }
    if app_open()? {
        return Err("close the BetterGMK87 app (icon near the clock) and Claude Code first".into());
    }
    let mut cable = Cable(info.open_device(&api).map_err(|e| e.to_string())?);
    let current = keyboard_crc(&mut cable)?;
    println!("firmware on the keyboard: CRC32 {current:#010X}");
    if current != CRC_V0105 {
        return Err("not the known V0105; nothing was flashed".into());
    }
    println!("\nTHIS CAN BRICK THE KEYBOARD. Do not unplug the cable or shut down the computer.");
    print!("To flash, type FLASH and press Enter: ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut s = String::new();
    std::io::stdin()
        .read_line(&mut s)
        .map_err(|e| e.to_string())?;
    if s.trim() != "FLASH" {
        return Err("cancelled; nothing was flashed".into());
    }
    let mut last = 0;
    send_image(&mut cable, &img, |i, n| {
        let pct = i * 100 / n;
        if pct != last {
            last = pct;
            print!("\r{pct}%  ");
            let _ = std::io::stdout().flush();
        }
    })
    .map_err(|e| format!("\n{e}\nDo not power off or retry yet: check the version first."))?;
    println!("\rthe keyboard accepted the image and will restart. Check the version before powering off.");
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
