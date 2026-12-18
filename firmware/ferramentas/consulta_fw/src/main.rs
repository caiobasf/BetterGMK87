//! Asks the keyboard for its firmware version and CRC32. **Read-only**: sends a single packet, the
//! same one as the "Get Fw Version" menu of the official updater, and never retries without a
//! response.
//!
//! Without `--enviar`, it only shows the interface it found.

use std::time::{Duration, Instant};

const VID: u16 = 0x320F;
const PID_CABO: u16 = 0x5055;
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
            d.vendor_id() == VID && d.product_id() == PID_CABO && d.usage_page() == USAGE_PAGE_FW
        })
        .ok_or("interface FFEF não encontrada; ligue o teclado pelo cabo")?;
    println!(
        "{} · revisão USB {:04x} · interface {}",
        info.product_string().unwrap_or("-"),
        info.release_number(),
        info.interface_number()
    );
    let dev = info.open_device(&api)?;
    let mut desc = [0u8; 4096];
    let n = dev.get_report_descriptor(&mut desc)?;
    println!("descritor: {}", hex(&desc[..n]));
    if std::env::args().nth(1).as_deref() != Some("--enviar") {
        println!("nada enviado (use --enviar)");
        return Ok(());
    }

    let mut pacote = [0xFFu8; 64];
    pacote[..4].copy_from_slice(&[REPORT_ID, 0x01, 0x00, 0x00]);
    println!("OUT {}", hex(&pacote[..12]));
    dev.write(&pacote)?;
    let fim = Instant::now() + Duration::from_secs(3);
    while Instant::now() < fim {
        let mut r = [0u8; 64];
        let n = dev.read_timeout(&mut r, 500)?;
        if n == 0 {
            continue;
        }
        println!("IN  {}", hex(&r[..n]));
        if n >= 12 && r[..4] == [REPORT_ID, 0x01, 0x08, 0x00] {
            let u = |i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
            println!("versão 0x{:08x} · CRC32 0x{:08X}", u(4), u(8));
            return Ok(());
        }
    }
    Err("sem resposta em 3 s; não repetir".into())
}
