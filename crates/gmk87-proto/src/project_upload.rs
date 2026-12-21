//! Uploading frames to the project firmware, over the cable or 2.4G (`firmware/README.md`).
//!
//! Only the requested frames are rewritten; the others stay as they are. Each one is assembled
//! in the keyboard's RAM, checked by CRC, written, read back and checked again.

use std::thread::sleep;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::error::{Error, Result};
use crate::frame_codec::{encode, EncodedFrame, FRAME_BYTES};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, VIA_PACKET};
use crate::MAX_TOTAL_FRAMES;

const START: u8 = 0x10;
const PIXELS: u8 = 0x11;
const CHECKSUM: u8 = 0x12;
const ERASE: u8 = 0x13;
const READY: u8 = 0x14;
const WRITE: u8 = 0x15;
const READ_BACK: u8 = 0x16;
const FINISH: u8 = 0x17;
const PIXELS_PALETTE: u8 = 0x18;
const PALETTE: u8 = 0x19;
const READ: u8 = 0x1A;
const SYSTEM_ERASE: u8 = 0x21;
const SYSTEM_WRITE: u8 = 0x22;
/// Password for the requests that touch the system graphics (v7).
const SYSTEM_KEY: [u8; 3] = *b"SYS";

const BLOCKS: u8 = 16;
const COLORS_PER_PACKET: usize = 14;
/// Attempts at the same request with no response. All of them can be repeated with no side
/// effects.
const ATTEMPTS: u32 = 8;
/// Erasing a frame takes ~0.35 s; the datasheet allows much more.
const BUSY_LIMIT: Duration = Duration::from_secs(5);

/// A frame to write.
pub struct FrameWrite<'a> {
    /// Position among the keyboard's 90.
    pub index: u8,
    /// RGB565 pixels (the start of [`crate::image::encode_frame`]).
    pub pixels: &'a [u8],
}

/// Rewrites the frames, in the given order (the best is the animation's order: each one is
/// compressed relative to the previous one). `progress` receives how many frames have finished,
/// with a fraction.
pub fn upload_frames(
    port: &mut impl ViaPort,
    frames: &[FrameWrite],
    mut progress: impl FnMut(f32),
) -> Result<()> {
    for f in frames {
        if usize::from(f.index) >= MAX_TOTAL_FRAMES || f.pixels.len() != FRAME_BYTES {
            return Err(Error::InvalidValue(format!("invalid frame {}", f.index)));
        }
    }
    command(port, START, 0, 0)?;
    let mut previous: Option<&[u8]> = None;
    let result = frames.iter().enumerate().try_for_each(|(i, frame)| {
        let mut step = |part: f32| progress(i as f32 + part);
        let mut done = write_frame(port, frame, previous, &mut step);
        if let Err(Error::Checksum(_)) = done {
            // The previous frame in RAM may not be what was assumed (a screen Fn key erases it).
            warn!(
                index = frame.index,
                "frame did not verify; retrying the whole frame"
            );
            done = write_frame(port, frame, None, &mut step);
        }
        previous = Some(frame.pixels);
        done
    });
    // Even on error, hand the animation back (without this it comes back on its own after 10 s).
    let finished = command(port, FINISH, 0, 0);
    result.and(finished.map(|_| ()))
}

fn write_frame(
    port: &mut impl ViaPort,
    frame: &FrameWrite,
    previous: Option<&[u8]>,
    step: &mut impl FnMut(f32),
) -> Result<()> {
    let started = Instant::now();
    let index = frame.index;
    // Erase while the pixels are in transit.
    when_ready(port, ERASE, index, 0)?;
    let encoded = encode(frame.pixels, previous);
    send_pixels(port, &encoded, |p| step(p * 0.6))?;
    let expected = checksum(frame.pixels);
    check(port, index, expected, "na chegada")?;
    for block in 0..BLOCKS {
        when_ready(port, WRITE, index, block)?;
        step(0.6 + 0.35 * f32::from(block + 1) / f32::from(BLOCKS));
    }
    when_ready(port, READ_BACK, index, 0)?;
    check(port, index, expected, "after writing")?;
    step(1.0);
    debug!(
        index,
        packets = encoded.packets(),
        ms = started.elapsed().as_millis() as u64,
        "frame written"
    );
    Ok(())
}

fn send_pixels(
    port: &mut impl ViaPort,
    encoded: &EncodedFrame,
    mut step: impl FnMut(f32),
) -> Result<()> {
    let mut packet = [0u8; VIA_PACKET];
    packet[0] = COMMAND;
    for (i, colors) in encoded
        .palette
        .iter()
        .flat_map(|p| p.chunks(COLORS_PER_PACKET))
        .enumerate()
    {
        packet[1] = PALETTE;
        packet[2] = (i * COLORS_PER_PACKET) as u8;
        packet[3] = colors.len() as u8;
        for (to, color) in packet[4..].as_chunks_mut::<2>().0.iter_mut().zip(colors) {
            to.copy_from_slice(color);
        }
        accepted(send(port, &packet)?)?;
    }
    packet[1] = if encoded.palette.is_some() {
        PIXELS_PALETTE
    } else {
        PIXELS
    };
    for (i, (start, ops)) in encoded.chunks.iter().enumerate() {
        packet[2..4].copy_from_slice(&start.to_le_bytes());
        packet[4..].copy_from_slice(ops);
        accepted(send(port, &packet)?)?;
        step((i + 1) as f32 / encoded.chunks.len() as f32);
    }
    Ok(())
}

fn check(port: &mut impl ViaPort, index: u8, expected: u32, when: &str) -> Result<()> {
    let r = when_ready(port, CHECKSUM, 0, 0)?;
    let got = u32::from_le_bytes([r[5], r[6], r[7], r[8]]);
    if got != expected {
        return Err(Error::Checksum(format!("frame {index}, {when}")));
    }
    Ok(())
}

/// Size of one page of the system graphics and how much of it fits in RAM at once.
const PAGE: usize = 0x1_0000;
const PIECE: usize = 4096;
const IN_RAM: usize = 15 * PIECE;

/// Rewrites the system graphics (pages 0–3: background and clock) with project firmware v7.
/// For each page: assembles in RAM and verifies, erases, writes in 4 KB pieces, reads back and
/// verifies (`firmware/README.md`, "Clock"). An interruption midway leaves at most one page
/// half-written, and repeating fixes it. `progress` goes from 0 to 1.
pub fn write_system(
    port: &mut impl ViaPort,
    image: &[u8],
    mut progress: impl FnMut(f32),
) -> Result<()> {
    if image.len() != 4 * PAGE {
        return Err(Error::InvalidValue(format!(
            "system drawings with {} bytes",
            image.len()
        )));
    }
    command(port, START, 0, 0)?;
    let result = (0..4u8).try_for_each(|page| {
        let data = &image[usize::from(page) * PAGE..][..PAGE];
        let mut step = |f: f32| progress((f32::from(page) + f) / 4.0);
        write_page(port, page, data, &mut step)
    });
    let finished = command(port, FINISH, 0, 0);
    result.and(finished.map(|_| ()))
}

fn write_page(
    port: &mut impl ViaPort,
    page: u8,
    data: &[u8],
    step: &mut impl FnMut(f32),
) -> Result<()> {
    let key = SYSTEM_KEY;
    // Pieces 0–14 fit together in RAM.
    load_ram(port, &data[..IN_RAM], |f| step(f * 0.45))?;
    check_ram(port, IN_RAM, &data[..IN_RAM], page, "na chegada")?;
    when_ready_with(
        port,
        &[COMMAND, SYSTEM_ERASE, page, 0, 0, key[0], key[1], key[2]],
    )?;
    for piece in 0..15u8 {
        when_ready_with(
            port,
            &[
                COMMAND,
                SYSTEM_WRITE,
                page,
                piece,
                piece,
                key[0],
                key[1],
                key[2],
            ],
        )?;
        step(0.45 + 0.3 * f32::from(piece + 1) / 15.0);
    }
    // Piece 15, from the start of RAM.
    let last = &data[IN_RAM..];
    load_ram(port, last, |f| step(0.75 + f * 0.1))?;
    check_ram(port, PIECE, last, page, "on arrival (end)")?;
    when_ready_with(
        port,
        &[COMMAND, SYSTEM_WRITE, page, 15, 0, key[0], key[1], key[2]],
    )?;
    // Read back from memory and verify.
    for (pos, part) in [
        (u16::from(page) * 16, &data[..IN_RAM]),
        (u16::from(page) * 16 + 15, last),
    ] {
        let [lo, hi] = pos.to_le_bytes();
        when_ready(port, READ, lo, hi)?;
        check_ram(port, part.len(), part, page, "after writing")?;
    }
    step(1.0);
    debug!(page, "system page written");
    Ok(())
}

/// Puts `bytes` at the start of the frame RAM (the rest stays zero), raw, as pixels.
fn load_ram(port: &mut impl ViaPort, bytes: &[u8], step: impl FnMut(f32)) -> Result<()> {
    let mut frame = bytes.to_vec();
    frame.resize(FRAME_BYTES, 0);
    send_pixels(port, &encode(&frame, None), step)
}

fn check_ram(port: &mut impl ViaPort, n: usize, part: &[u8], page: u8, when: &str) -> Result<()> {
    let [lo, hi] = (n as u16).to_le_bytes();
    let r = when_ready(port, CHECKSUM, lo, hi)?;
    let got = u32::from_le_bytes([r[5], r[6], r[7], r[8]]);
    if got != checksum(part) {
        return Err(Error::Checksum(format!("system page {page}, {when}")));
    }
    Ok(())
}

/// CRC32 without the final inversion, as the firmware computes it.
pub fn checksum(data: &[u8]) -> u32 {
    data.iter().fold(u32::MAX, |c, &b| {
        (0..8).fold(c ^ u32::from(b), |c, _| {
            c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

fn command(port: &mut impl ViaPort, sub: u8, a: u8, b: u8) -> Result<[u8; VIA_PACKET]> {
    let mut p = [0u8; VIA_PACKET];
    p[..4].copy_from_slice(&[COMMAND, sub, a, b]);
    accepted(send(port, &p)?)
}

/// Makes the request, waiting while the image memory is busy.
fn when_ready(port: &mut impl ViaPort, sub: u8, a: u8, b: u8) -> Result<[u8; VIA_PACKET]> {
    when_ready_with(port, &[COMMAND, sub, a, b])
}

fn when_ready_with(port: &mut impl ViaPort, args: &[u8]) -> Result<[u8; VIA_PACKET]> {
    let started = Instant::now();
    let mut ask = [0u8; VIA_PACKET];
    ask[..args.len()].copy_from_slice(args);
    let mut p = [0u8; VIA_PACKET];
    loop {
        p[..4].copy_from_slice(&[COMMAND, READY, 0, 0]);
        if send(port, &p)?[4] == 0 {
            let r = send(port, &ask)?;
            if r[4] != 2 {
                return accepted(r);
            }
        }
        if started.elapsed() > BUSY_LIMIT {
            return Err(Error::InvalidValue(
                "the keyboard's image memory did not become ready".into(),
            ));
        }
        sleep(Duration::from_millis(5));
    }
}

fn accepted(r: [u8; VIA_PACKET]) -> Result<[u8; VIA_PACKET]> {
    match r[4] {
        0 => Ok(r),
        s => Err(Error::InvalidValue(format!(
            "the keyboard refused upload request 0x{:02x} ({s})",
            r[1]
        ))),
    }
}

/// Sends and waits for the response to the same request (first 4 bytes), repeating if it does
/// not come.
fn send(port: &mut impl ViaPort, packet: &[u8; VIA_PACKET]) -> Result<[u8; VIA_PACKET]> {
    let mut attempt = 1;
    loop {
        match exchange(port, packet, 4) {
            Err(Error::Timeout { .. }) if attempt < ATTEMPTS => {
                attempt += 1;
                debug!(attempt, sub = packet[1], "no reply; repeating");
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::{decode_chunk, Pixel, CHUNK};

    /// Fake project firmware v7: only the RAM part, the system memory and the requests.
    struct V7 {
        ram: Vec<u8>,
        memory: Vec<u8>,
        palette: Vec<Pixel>,
        open: bool,
        reply: Option<[u8; VIA_PACKET]>,
        erased: Vec<u8>,
    }

    impl V7 {
        fn new() -> Self {
            Self {
                ram: vec![0; FRAME_BYTES],
                memory: vec![0x55; 0x80_0000],
                palette: vec![[0; 2]; 256],
                open: false,
                reply: None,
                erased: Vec::new(),
            }
        }

        fn handle(&mut self, p: &[u8; VIA_PACKET]) -> u8 {
            let key = &p[5..8] == b"SYS";
            match p[1] {
                START => self.open = true,
                FINISH => self.open = false,
                READY => {}
                PALETTE => {
                    for k in 0..usize::from(p[3]) {
                        self.palette[usize::from(p[2]) + k] = [p[4 + 2 * k], p[5 + 2 * k]];
                    }
                }
                PIXELS | PIXELS_PALETTE => {
                    let start = u16::from_le_bytes([p[2], p[3]]);
                    let ops: &[u8; CHUNK] = p[4..4 + CHUNK].try_into().unwrap();
                    let pal = (p[1] == PIXELS_PALETTE).then_some(&self.palette[..]);
                    if decode_chunk(&mut self.ram, pal, start, ops).is_none() {
                        return 1;
                    }
                }
                CHECKSUM => {
                    let n = match usize::from(u16::from_le_bytes([p[2], p[3]])) {
                        0 => FRAME_BYTES,
                        n if n <= FRAME_BYTES => n,
                        _ => return 1,
                    };
                    let c = checksum(&self.ram[..n]).to_le_bytes();
                    let mut r = *p;
                    r[4] = 0;
                    r[5..9].copy_from_slice(&c);
                    self.reply = Some(r);
                    return 0;
                }
                READ => {
                    let at = usize::from(u16::from_le_bytes([p[2], p[3]])) * PIECE;
                    self.ram.copy_from_slice(&self.memory[at..at + FRAME_BYTES]);
                }
                SYSTEM_ERASE if self.open && key && p[2] < 4 => {
                    let at = usize::from(p[2]) * PAGE;
                    self.memory[at..at + PAGE].fill(0xFF);
                    self.erased.push(p[2]);
                }
                SYSTEM_WRITE if self.open && key && p[2] < 4 && p[3] < 16 && p[4] < 15 => {
                    let to = usize::from(p[2]) * PAGE + usize::from(p[3]) * PIECE;
                    let from = usize::from(p[4]) * PIECE;
                    let piece = self.ram[from..from + PIECE].to_vec();
                    self.memory[to..to + PIECE].copy_from_slice(&piece);
                }
                _ => return 1,
            }
            0
        }
    }

    impl ViaPort for V7 {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            assert_eq!(p[0], COMMAND);
            self.reply = None;
            let status = self.handle(p);
            if self.reply.is_none() {
                let mut r = *p;
                r[4] = status;
                self.reply = Some(r);
            }
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.reply.take().map(|r| r.to_vec()))
        }
    }

    #[test]
    fn system_pages_are_written_and_nothing_else_changes() {
        let mut kb = V7::new();
        let image: Vec<u8> = (0..4 * PAGE).map(|i| (i * 7 + i / 977) as u8).collect();
        let mut last = 0.0;
        write_system(&mut kb, &image, |p| {
            assert!(p >= last - 1e-6);
            last = p;
        })
        .unwrap();
        assert!((last - 1.0).abs() < 1e-6);
        assert_eq!(&kb.memory[..4 * PAGE], &image[..]);
        assert!(kb.memory[4 * PAGE..].iter().all(|&b| b == 0x55));
        assert_eq!(kb.erased, [0, 1, 2, 3]);
        assert!(!kb.open);
    }

    #[test]
    fn wrong_size_is_refused_before_talking() {
        let mut kb = V7::new();
        assert!(write_system(&mut kb, &[0; 10], |_| {}).is_err());
        assert!(kb.erased.is_empty());
    }
}
