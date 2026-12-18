//! Compression of the frames sent to the project firmware (`firmware/README.md`, upload over 2.4G).
//!
//! The keyboard keeps the previous frame in RAM, so whatever did not change costs almost nothing.
//! Each packet carries the position of the first pixel and a handful of **whole** operations:
//! repeating a packet gives the same result, so a packet with no response can be sent again.
//!
//! Operation = 1 byte: 2 bits of type and 6 of length (0–62 = 1–63 pixels; 63 = length in the
//! next 2 bytes, low byte first). Types:
//! `0` literals (the pixels follow) · `1` keep what is already in the frame · `2` repeat the
//! pixel that follows · `3` copy from behind (the distance in pixels follows, 2 bytes).
//!
//! Pixels are 2 bytes (RGB565 as it goes to the screen) or 1 (palette index, if the frame has up
//! to 256 colors).

use std::collections::HashMap;

use crate::{DISPLAY_HEIGHT, DISPLAY_WIDTH};

pub const PIXELS: usize = DISPLAY_WIDTH * DISPLAY_HEIGHT;
pub const FRAME_BYTES: usize = PIXELS * 2;
/// Operation bytes in each 32-byte packet.
pub const CHUNK: usize = 28;
/// Operation that changes nothing, to pad out the packet.
const FILL: u8 = 1 << 6;
const SHORT: usize = 63;

pub type Pixel = [u8; 2];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedFrame {
    /// Colors, if the pixels go as indices.
    pub palette: Option<Vec<Pixel>>,
    /// (first pixel, operations).
    pub chunks: Vec<(u16, [u8; CHUNK])>,
}

impl EncodedFrame {
    /// Packets needed, including the palette ones (14 colors in each).
    pub fn packets(&self) -> usize {
        self.chunks.len() + self.palette.as_ref().map_or(0, |p| p.len().div_ceil(14))
    }
}

fn pixels(frame: &[u8]) -> Vec<Pixel> {
    assert_eq!(frame.len(), FRAME_BYTES);
    frame.as_chunks::<2>().0.to_vec()
}

/// Compresses `frame`. `previous` is the frame in the keyboard's RAM, if known.
pub fn encode(frame: &[u8], previous: Option<&[u8]>) -> EncodedFrame {
    let cur = pixels(frame);
    let prev = previous.map(pixels);
    let wide = encode_with(&cur, prev.as_deref(), None);
    let mut colors: Vec<Pixel> = Vec::new();
    let mut index = HashMap::new();
    for p in &cur {
        if !index.contains_key(p) {
            if colors.len() == 256 {
                return wide;
            }
            index.insert(*p, colors.len() as u8);
            colors.push(*p);
        }
    }
    let mut narrow = encode_with(&cur, prev.as_deref(), Some(&index));
    narrow.palette = Some(colors);
    if narrow.packets() < wide.packets() {
        narrow
    } else {
        wide
    }
}

/// A chosen operation: type, pixels covered and copy distance.
enum Op {
    Literal,
    Skip(usize),
    Repeat(usize),
    Copy(usize, usize),
}

fn run(max: usize, eq: impl Fn(usize) -> bool) -> usize {
    (0..max).take_while(|&i| eq(i)).count()
}

fn encode_with(
    cur: &[Pixel],
    prev: Option<&[Pixel]>,
    index: Option<&HashMap<Pixel, u8>>,
) -> EncodedFrame {
    let size = if index.is_some() { 1 } else { 2 };
    // Recent positions of each 4-pixel sequence.
    let mut seen: HashMap<[Pixel; 4], Vec<usize>> = HashMap::new();
    let mut chunks = Vec::new();
    let mut chunk = Vec::with_capacity(CHUNK);
    let mut start = 0;
    let mut literal: Option<usize> = None; // where the byte of the open literal run is
    let mut pos = 0;
    let close = |chunk: &mut Vec<u8>, start: usize, chunks: &mut Vec<(u16, [u8; CHUNK])>| {
        chunk.resize(CHUNK, FILL);
        chunks.push((start as u16, chunk[..].try_into().expect("tamanho fixo")));
        chunk.clear();
    };
    while pos < cur.len() {
        let left = cur.len() - pos;
        let op = best(cur, prev, &seen, pos, left, size);
        let extra = |n: usize| if n > SHORT { 2 } else { 0 };
        let (kind, n, need) = match op {
            Op::Literal => (0, 1, size + usize::from(literal.is_none())),
            Op::Skip(n) => (1, n, 1 + extra(n)),
            Op::Repeat(n) => (2, n, 1 + extra(n) + size),
            Op::Copy(n, _) => (3, n, 1 + extra(n) + 2),
        };
        if chunk.len() + need > CHUNK {
            close(&mut chunk, start, &mut chunks);
            start = pos;
            literal = None;
            continue;
        }
        let put = |chunk: &mut Vec<u8>, p: Pixel| match index {
            Some(i) => chunk.push(i[&p]),
            None => chunk.extend_from_slice(&p),
        };
        if kind == 0 {
            match literal {
                Some(at) => {
                    chunk[at] += 1;
                    if usize::from(chunk[at]) + 1 == SHORT {
                        literal = None;
                    }
                }
                None => {
                    literal = Some(chunk.len());
                    chunk.push(0);
                }
            }
            put(&mut chunk, cur[pos]);
        } else {
            literal = None;
            if n > SHORT {
                chunk.push(kind << 6 | SHORT as u8);
                chunk.extend_from_slice(&(n as u16).to_le_bytes());
            } else {
                chunk.push(kind << 6 | (n - 1) as u8);
            }
            match op {
                Op::Repeat(_) => put(&mut chunk, cur[pos]),
                Op::Copy(_, d) => chunk.extend_from_slice(&(d as u16).to_le_bytes()),
                _ => {}
            }
        }
        for p in pos..(pos + n).min(cur.len().saturating_sub(3)) {
            let list = seen
                .entry([cur[p], cur[p + 1], cur[p + 2], cur[p + 3]])
                .or_default();
            if list.len() >= 64 {
                list.remove(0);
            }
            list.push(p);
        }
        pos += n;
    }
    if !chunk.is_empty() {
        close(&mut chunk, start, &mut chunks);
    }
    EncodedFrame {
        palette: None,
        chunks,
    }
}

/// The operation that saves the most bytes starting at `pos`.
fn best(
    cur: &[Pixel],
    prev: Option<&[Pixel]>,
    seen: &HashMap<[Pixel; 4], Vec<usize>>,
    pos: usize,
    left: usize,
    size: usize,
) -> Op {
    let gain = |n: usize, cost: usize| {
        let cost = cost + if n > SHORT { 2 } else { 0 };
        (n * size) as i64 - cost as i64
    };
    let mut choice = (0, Op::Literal);
    let mut offer = |g: i64, op: Op| {
        if g > choice.0 {
            choice = (g, op);
        }
    };
    if let Some(prev) = prev {
        let n = run(left, |i| prev[pos + i] == cur[pos + i]);
        offer(gain(n, 1), Op::Skip(n));
    }
    let n = run(left, |i| cur[pos + i] == cur[pos]);
    offer(gain(n, 1 + size), Op::Repeat(n));
    if left >= 4 {
        let key = [cur[pos], cur[pos + 1], cur[pos + 2], cur[pos + 3]];
        for &from in seen.get(&key).into_iter().flatten().rev() {
            let n = run(left, |i| cur[from + i] == cur[pos + i]);
            offer(gain(n, 3), Op::Copy(n, pos - from));
        }
    }
    choice.1
}

/// Undoes a packet over `frame`, like the firmware. `None` if it is invalid.
pub fn decode_chunk(
    frame: &mut [u8],
    palette: Option<&[Pixel]>,
    start: u16,
    ops: &[u8; CHUNK],
) -> Option<()> {
    let mut at = usize::from(start);
    let mut bytes = ops.iter().copied();
    while at < PIXELS {
        let Some(op) = bytes.next() else { break };
        let mut n = usize::from(op & 63) + 1;
        if n > SHORT {
            n = usize::from(u16::from_le_bytes([bytes.next()?, bytes.next()?]));
        }
        if n == 0 || n > PIXELS - at {
            return None;
        }
        let pixel = |bytes: &mut dyn Iterator<Item = u8>| -> Option<Pixel> {
            let a = bytes.next()?;
            match palette {
                Some(p) => p.get(usize::from(a)).copied(),
                None => Some([a, bytes.next()?]),
            }
        };
        match op >> 6 {
            0 => {
                for i in at..at + n {
                    let p = pixel(&mut bytes)?;
                    frame[2 * i..2 * i + 2].copy_from_slice(&p);
                }
            }
            1 => {}
            2 => {
                let p = pixel(&mut bytes)?;
                for i in at..at + n {
                    frame[2 * i..2 * i + 2].copy_from_slice(&p);
                }
            }
            _ => {
                let d = usize::from(u16::from_le_bytes([bytes.next()?, bytes.next()?]));
                if d == 0 || d > at {
                    return None;
                }
                for i in at..at + n {
                    frame.copy_within(2 * (i - d)..2 * (i - d) + 2, 2 * i);
                }
            }
        }
        at += n;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(frame: &[u8], previous: Option<&[u8]>) -> usize {
        let e = encode(frame, previous);
        let mut ram = previous.map_or_else(|| vec![0xEE; FRAME_BYTES], <[u8]>::to_vec);
        for (start, ops) in &e.chunks {
            // Twice: repeating a packet must not change the result.
            for _ in 0..2 {
                decode_chunk(&mut ram, e.palette.as_deref(), *start, ops).unwrap();
            }
        }
        assert!(ram == frame, "quadro diferente");
        e.packets()
    }

    fn noise(mut s: u32, colors: u32) -> Vec<u8> {
        (0..PIXELS)
            .flat_map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((s >> 8) % colors * 251).to_be_bytes()[2..].to_vec()
            })
            .collect()
    }

    #[test]
    fn survives_every_kind_of_frame() {
        let flat = vec![0x12; FRAME_BYTES];
        assert_eq!(round_trip(&flat, None), 1);
        assert_eq!(round_trip(&flat, Some(&flat)), 1);
        let few = noise(1, 7);
        let many = noise(2, 60_000);
        let direct = round_trip(&many, None);
        assert!(direct <= PIXELS.div_ceil(13) + 1, "{direct}");
        assert!(round_trip(&few, None) < direct / 2 + 40);
        assert_eq!(round_trip(&many, Some(&many)), 1);
        round_trip(&few, Some(&many));
        let mut moved = many.clone();
        moved.rotate_right(480);
        assert!(round_trip(&moved, Some(&many)) > 1);
    }

    #[test]
    fn bad_packets_are_refused() {
        let mut f = vec![0; FRAME_BYTES];
        let ops = |b: &[u8]| {
            let mut o = [FILL; CHUNK];
            o[..b.len()].copy_from_slice(b);
            o
        };
        let last = (PIXELS - 1) as u16;
        assert!(decode_chunk(&mut f, None, last, &ops(&[0x81, 1, 2])).is_none());
        assert!(decode_chunk(&mut f, None, 5, &ops(&[0xC0, 6, 0])).is_none());
        assert!(decode_chunk(&mut f, None, 5, &ops(&[0xC0, 0, 0])).is_none());
        assert!(decode_chunk(&mut f, None, 0, &ops(&[0x3F, 0xFF, 0xFF])).is_none());
        assert!(decode_chunk(&mut f, Some(&[[1, 2]]), 0, &ops(&[0x00, 1])).is_none());
    }
}
