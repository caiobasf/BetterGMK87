//! Talks to the project firmware (VIA `0x04`), over the cable or the 2.4G receiver.
//!
//! screen                                shows who responds and the current screen
//! screen confirm                        the image becomes the one kept after power-up (writes; cable only)
//! screen revert                         the V0105 comes back after power-up (writes; cable only)
//! screen MODE FRAMES0 FRAMES1 DELAY     switches the screen until power-off (fields in firmware/README.md)

use std::time::{Duration, Instant};

use flasher::chip_copy::{read_flash, ViaPort};

struct Hid(hidapi::HidDevice);

impl ViaPort for Hid {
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

fn ask(h: &mut Hid, request: &[u8]) -> Result<Vec<u8>, String> {
    let mut p = [0; 32];
    p[..request.len()].copy_from_slice(request);
    let t = Instant::now();
    h.send(&p)?;
    let r = h
        .receive(Duration::from_secs(5))?
        .ok_or("no response; do not retry")?;
    println!("response in {:.1?}: {:02x?}", t.elapsed(), &r[..12]);
    if r[..2] != request[..2] {
        return Err("the keyboard is not running the project firmware".into());
    }
    Ok(r)
}

fn run() -> Result<(), String> {
    let fixed = match std::env::args().nth(1).as_deref() {
        Some("confirm") => Some([4, 2, b'S', b'I', b'M']),
        Some("revert") => Some([4, 3, b'V', b'O', b'L']),
        _ => None,
    };
    let args = std::env::args()
        .skip(if fixed.is_some() { 2 } else { 1 })
        .map(|a| a.parse::<u16>().map_err(|e| format!("{a}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let find = |pid| {
        api.device_list()
            .find(move |d| (d.vendor_id(), d.product_id(), d.usage_page()) == (0x320F, pid, 0xFF60))
    };
    let (name, info) = match (find(0x5055), find(0x5088)) {
        (Some(d), _) => ("cable", d),
        (None, Some(d)) => ("2.4G receiver", d),
        _ => return Err("neither a keyboard on the cable nor a 2.4G receiver".into()),
    };
    println!("over {name}");
    let mut h = Hid(info.open_device(&api).map_err(|e| e.to_string())?);
    let r = ask(&mut h, &[4, 0])?;
    if &r[2..4] != b"KS" {
        return Err("wrong identification".into());
    }
    println!(
        "project firmware v{}, features {:#04b}, connection {} (2 cable, 1 2.4G)",
        r[4], r[5], r[6]
    );
    println!(
        "screen: mode {}, frames {}/{}, delay {} ms",
        r[7],
        r[8],
        r[9],
        u16::from_le_bytes([r[10], r[11]])
    );
    if let Some(request) = fixed {
        if name != "cable" || r[5] & 4 == 0 {
            return Err("only over the cable, and with an image that has this command".into());
        }
        let r = ask(&mut h, &request)?;
        if r[2] != 0 {
            return Err(
                "the keyboard refused; check the banks with `screen` before powering off".into(),
            );
        }
        println!("done");
    }
    match args[..] {
        [] => {
            for bank in [0, 0x4_0000] {
                let c = read_flash(&mut h, bank + 0x18, 12, |_| {})?;
                println!(
                    "bank {bank:#x}: size {:#x}, {}",
                    u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    if c[8] == 0x4B {
                        "boots next time"
                    } else {
                        "deactivated"
                    }
                );
            }
        }
        [mode, f0, f1, delay] if mode.max(f0).max(f1) <= 255 => {
            let [a, b] = delay.to_le_bytes();
            let r = ask(&mut h, &[4, 1, mode as u8, f0 as u8, f1 as u8, a, b])?;
            println!(
                "{}",
                if r[2] == 0 {
                    "screen switched"
                } else {
                    "request refused"
                }
            );
        }
        _ => return Err("usage: screen [MODE FRAMES0 FRAMES1 DELAY_MS]".into()),
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
