//! Measures whether the keyboard answers VIA through the 2.4G receiver, and how long it takes.
//! **Read-only**: the only commands are `0x01` (VIA protocol version) and `0x12` (read keys).
//! Stops at the first missing response, without retrying.
//!
//! With no argument, it only lists the interfaces. `--send` measures the timing; `--keys` reads
//! the 4 layers and prints them in hex, one per line (same format as `BetterGMK87-cli backup`).

use std::time::{Duration, Instant};

const VID: u16 = 0x320F;
const PID_RECEIVER: u16 = 0x5088;
const USAGE_PAGE_VIA: u16 = 0xFF60;
const GET_PROTOCOL_VERSION: u8 = 0x01;
const GET_KEYMAP_BUFFER: u8 = 0x12;
const LAYERS: usize = 4;
const BYTES_PER_LAYER: usize = 240;
/// Divides `BYTES_PER_LAYER`: no read crosses two layers.
const CHUNK: usize = 24;
const SAMPLES: usize = 50;

/// Sends a command and waits for the response that echoes the command and the `args`.
fn ask(
    dev: &hidapi::HidDevice,
    command: u8,
    args: &[u8],
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    // Byte 0 = report ID (the interface doesn't use one, so 0), then the 32 VIA bytes.
    let mut packet = [0u8; 33];
    packet[1] = command;
    packet[2..2 + args.len()].copy_from_slice(args);
    dev.write(&packet)?;
    let mut r = [0u8; 64];
    let n = dev.read_timeout(&mut r, 1000)?;
    if n == 0 {
        return Err("no response in 1 s; do not retry".into());
    }
    if n < 32 || r[0] != command || r[1..1 + args.len()] != *args {
        return Err(format!("unexpected response: {:02x?}", &r[..n]).into());
    }
    Ok(r[..32].to_vec())
}

fn query(dev: &hidapi::HidDevice) -> Result<(u16, Duration), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let r = ask(dev, GET_PROTOCOL_VERSION, &[])?;
    Ok((u16::from_be_bytes([r[1], r[2]]), start.elapsed()))
}

fn read_keys(dev: &hidapi::HidDevice) -> Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let mut keys = Vec::with_capacity(LAYERS * BYTES_PER_LAYER);
    while keys.len() < LAYERS * BYTES_PER_LAYER {
        let [high, low] = (keys.len() as u16).to_be_bytes();
        let r = ask(dev, GET_KEYMAP_BUFFER, &[high, low, CHUNK as u8])?;
        keys.extend_from_slice(&r[4..4 + CHUNK]);
    }
    eprintln!("{} bytes in {:?}", keys.len(), start.elapsed());
    for layer in keys.chunks(BYTES_PER_LAYER) {
        let hex: String = layer.iter().map(|b| format!("{b:02x}")).collect();
        println!("layer {hex}");
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = hidapi::HidApi::new()?;
    for d in api.device_list().filter(|d| d.vendor_id() == VID) {
        println!(
            "{:04x} · interface {} · usage page {:04x}",
            d.product_id(),
            d.interface_number(),
            d.usage_page()
        );
    }
    let info = api
        .device_list()
        .find(|d| {
            d.vendor_id() == VID
                && d.product_id() == PID_RECEIVER
                && d.usage_page() == USAGE_PAGE_VIA
        })
        .ok_or("receiver VIA interface (FF60) not found")?;
    println!("receiver VIA interface found");
    let mode = std::env::args().nth(1);
    if !matches!(mode.as_deref(), Some("--send" | "--keys")) {
        println!("nothing sent (use --send or --keys)");
        return Ok(());
    }

    let dev = info.open_device(&api)?;
    if mode.as_deref() == Some("--keys") {
        return read_keys(&dev);
    }
    let (version, first) = query(&dev)?;
    println!("VIA protocol {version} · first response in {first:?}");
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        times.push(query(&dev)?.1);
    }
    times.sort();
    println!(
        "{SAMPLES} queries: min {:?} · median {:?} · max {:?}",
        times[0],
        times[SAMPLES / 2],
        times[SAMPLES - 1]
    );
    Ok(())
}
