//! Video over the cable, project firmware v6+. RAM only, nothing is written.
//! Each 4×4 block is two palette colors plus a mask (5 bytes).

use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::packet::{checksum, Packet, MAX_PAYLOAD, REPORT_ID};
use crate::transport::Transport;

/// 60 × 33 blocks: 1 pixel row at the top and 2 at the bottom stay black.
pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 132;
const COLS: usize = WIDTH / 4;
pub const BLOCKS: usize = COLS * (HEIGHT / 4);
pub const PER_PACKET: usize = MAX_PAYLOAD / 5;

/// Interface `FF1C`.
pub const COMMAND: u8 = 0x10;
const VIDEO: u8 = COMMAND;
const TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Clone, Copy)]
enum Op {
    Begin = 0,
    Palette = 1,
    Blocks = 2,
    Show = 3,
    End = 4,
}

fn packet(op: Op, arg: u16, data: &[u8]) -> Packet {
    let mut p = [0; crate::packet::PACKET_LEN];
    p[0] = REPORT_ID;
    p[3] = VIDEO;
    p[4] = data.len() as u8;
    p[5] = op as u8;
    p[6..8].copy_from_slice(&arg.to_le_bytes());
    p[8..8 + data.len()].copy_from_slice(data);
    let sum = checksum(&p);
    p[1..3].copy_from_slice(&sum.to_le_bytes());
    p
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    colors: [u8; 2],
    mask: u16,
}

/// Picks the blocks of each frame; no I/O.
pub struct Encoder {
    palette: [[i32; 3]; 256],
    /// Palette indices on screen now.
    shown: Vec<u8>,
    /// Blocks drawn with an earlier palette: the screen keeps their old colors.
    stale: Vec<bool>,
}

impl Default for Encoder {
    fn default() -> Self {
        Self {
            palette: [[0; 3]; 256],
            shown: vec![0; WIDTH * HEIGHT],
            stale: vec![false; BLOCKS],
        }
    }
}

fn pixels(block: usize) -> impl Iterator<Item = usize> {
    let start = block / COLS * 4 * WIDTH + block % COLS * 4;
    (0..16).map(move |i| start + i / 4 * WIDTH + i % 4)
}

impl Encoder {
    fn set_palette(&mut self, colors: &[[u8; 3]; 256]) {
        self.palette = colors.map(|c| c.map(i32::from));
        for b in 0..BLOCKS {
            // Index 0 is black in every palette, so a screen not drawn on yet stays valid.
            self.stale[b] |= pixels(b).any(|i| self.shown[i] != 0);
        }
    }

    fn distance(&self, a: u8, b: u8) -> i32 {
        let (a, b) = (self.palette[usize::from(a)], self.palette[usize::from(b)]);
        (0..3).map(|i| (a[i] - b[i]).pow(2)).sum()
    }

    fn encode_block(&self, px: &[u8; 16]) -> (Block, i32) {
        let luma = |c: u8| {
            let [r, g, b] = self.palette[usize::from(c)];
            2 * r + 4 * g + b
        };
        let mean = px.iter().map(|&c| luma(c)).sum::<i32>() / 16;
        // One color for the dark pixels, one for the light: the one with least error in its group.
        let best = |bright: bool| {
            let group = || {
                px.iter()
                    .copied()
                    .filter(move |&c| (luma(c) > mean) == bright)
            };
            group().min_by_key(|&c| group().map(|o| self.distance(c, o)).sum::<i32>())
        };
        let low = best(false).unwrap_or(px[0]);
        let high = best(true).unwrap_or(low);
        let (mut mask, mut error) = (0, 0);
        for (i, &c) in px.iter().enumerate() {
            let (a, b) = (self.distance(c, low), self.distance(c, high));
            if b < a {
                mask |= 1 << i;
            }
            error += a.min(b);
        }
        let block = Block {
            colors: [low, high],
            mask,
        };
        (block, error)
    }

    /// At most `budget` packets, taking the blocks that gain the most; the rest waits for the
    /// next frames. Empty if the screen already matches `frame` (palette indices).
    pub fn encode(&mut self, frame: &[u8], budget: usize) -> Vec<Packet> {
        assert_eq!(frame.len(), WIDTH * HEIGHT);
        let mut changes: Vec<(i32, usize, Block)> = (0..BLOCKS)
            .filter_map(|b| {
                let mut px = [0; 16];
                let mut now = 0;
                for (p, i) in px.iter_mut().zip(pixels(b)) {
                    *p = frame[i];
                    now += self.distance(*p, self.shown[i]);
                }
                if self.stale[b] {
                    // More than any difference in colors: these blocks go first.
                    now = i32::MAX;
                }
                if now == 0 {
                    return None;
                }
                let (block, error) = self.encode_block(&px);
                (error < now).then_some((now - error, b, block))
            })
            .collect();
        changes.sort_by_key(|&(gain, ..)| std::cmp::Reverse(gain));
        changes.truncate(budget * PER_PACKET);
        changes.sort_by_key(|&(_, b, _)| b);

        let mut out = Vec::new();
        let (mut start, mut next) = (0, 0);
        let mut data = Vec::with_capacity(MAX_PAYLOAD);
        for (_, b, block) in changes {
            if !data.is_empty() && (data.len() == PER_PACKET * 5 || b - next > 255) {
                // Scattered blocks open extra packets; stop at the budget.
                out.push(packet(Op::Blocks, start as u16, &data));
                data.clear();
                if out.len() == budget {
                    return out;
                }
            }
            if data.is_empty() {
                (start, next) = (b, b);
            }
            let [lo, hi] = block.mask.to_le_bytes();
            data.extend([(b - next) as u8, block.colors[0], block.colors[1], lo, hi]);
            next = b + 1;
            self.stale[b] = false;
            for (k, i) in pixels(b).enumerate() {
                self.shown[i] = block.colors[usize::from(block.mask >> k & 1)];
            }
        }
        if !data.is_empty() {
            out.push(packet(Op::Blocks, start as u16, &data));
        }
        out
    }
}

/// What the screen shows of a frame once every packet has arrived, in palette indices.
pub fn preview(palette: &[[u8; 3]; 256], frame: &[u8]) -> Vec<u8> {
    let mut encoder = Encoder {
        palette: palette.map(|c| c.map(i32::from)),
        ..Encoder::default()
    };
    encoder.encode(frame, BLOCKS);
    encoder.shown
}

/// [`Video::end`] gives the screen back; if the program dies it returns by itself after 10 s.
pub struct Video<T: Transport> {
    transport: T,
    encoder: Encoder,
}

impl<T: Transport> Video<T> {
    pub fn begin(transport: T) -> Result<Self> {
        let mut v = Self {
            transport,
            encoder: Encoder::default(),
        };
        v.ask(Op::Begin)?;
        Ok(v)
    }

    pub fn set_palette(&mut self, colors: &[[u8; 3]; 256]) -> Result<()> {
        self.encoder.set_palette(colors);
        let bytes: Vec<u8> = colors
            .iter()
            .flat_map(|&[r, g, b]| {
                (u16::from(r >> 3) << 11 | u16::from(g >> 2) << 5 | u16::from(b >> 3)).to_be_bytes()
            })
            .collect();
        for (i, chunk) in bytes.chunks(MAX_PAYLOAD).enumerate() {
            let first = (i * MAX_PAYLOAD / 2) as u16;
            self.transport.write(&packet(Op::Palette, first, chunk))?;
        }
        Ok(())
    }

    /// Returns the number of block packets sent.
    pub fn frame(&mut self, frame: &[u8], budget: usize) -> Result<usize> {
        let packets = self.encoder.encode(frame, budget);
        for p in &packets {
            self.transport.write(p)?;
        }
        self.ask(Op::Show)?;
        Ok(packets.len())
    }

    pub fn end(mut self) -> Result<()> {
        self.ask(Op::End)
    }

    /// Sends a request with a response; retries only if the keyboard says the screen is busy.
    fn ask(&mut self, op: Op) -> Result<()> {
        let p = packet(op, 0, &[]);
        let timeout = Error::Timeout {
            command: VIDEO,
            pos: op as u32,
            timeout: TIMEOUT,
        };
        let deadline = Instant::now() + TIMEOUT;
        self.transport.write(&p)?;
        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(r) = self.transport.read(left)? else {
                break;
            };
            if r.len() < 8 || r[..4] != p[..4] {
                continue;
            }
            match r[7] {
                0 => return Ok(()),
                2 => self.transport.write(&p)?,
                _ => return Err(Error::NotProjectFirmware),
            }
        }
        Err(timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray() -> Encoder {
        Encoder {
            palette: std::array::from_fn(|i| [i as i32; 3]),
            ..Encoder::default()
        }
    }

    #[test]
    fn converges_and_then_sends_nothing() {
        let frame: Vec<u8> = (0..WIDTH * HEIGHT)
            .map(|i| {
                if (i / 7 + i / WIDTH).is_multiple_of(3) {
                    200
                } else {
                    40
                }
            })
            .collect();
        let mut e = gray();
        let mut rounds = 0;
        while !e.encode(&frame, 40).is_empty() {
            rounds += 1;
            assert!(rounds < 20);
        }
        assert!(rounds > 1, "the packet limit was not respected");
        assert_eq!(e.shown, frame, "two colors per block fit without loss");
    }

    #[test]
    fn session_with_the_simulator() {
        let mut v = Video::begin(crate::mock::SimulatedKeyboard::default()).unwrap();
        v.set_palette(&std::array::from_fn(|i| [i as u8; 3]))
            .unwrap();
        let mut frame = vec![0u8; WIDTH * HEIGHT];
        frame[..WIDTH * 4].fill(200);
        assert!(v.frame(&frame, 40).unwrap() > 0);
        // Nothing changed: only the "show" goes out.
        assert_eq!(v.frame(&frame, 40).unwrap(), 0);
        v.end().unwrap();
    }

    #[test]
    fn a_new_palette_repaints_the_screen() {
        let mut e = gray();
        let frame = vec![9u8; WIDTH * HEIGHT];
        e.encode(&frame, BLOCKS);
        assert!(e.encode(&frame, BLOCKS).is_empty());
        e.set_palette(&std::array::from_fn(|i| [0, i as u8, 0]));
        assert!(!e.encode(&frame, BLOCKS).is_empty());
        assert!(e.encode(&frame, BLOCKS).is_empty());
    }

    #[test]
    fn budget_is_a_hard_limit() {
        let mut e = gray();
        let frame: Vec<u8> = (0..WIDTH * HEIGHT).map(|i| (i * 31 % 251) as u8).collect();
        assert_eq!(e.encode(&frame, 9).len(), 9);
    }
}
