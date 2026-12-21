//! Command 0x04: identification and screen switching, checking down to the frame the firmware fetches.

use crate::cpu::{Cpu, Stop};
use crate::via;

const CONFIG: u32 = 0x8_0520;
/// Routine that animates the screen, called by the main loop on every connection (runs from RAM).
const ANIMATE_FN: u32 = 0x767C;
/// Tells whether the screen is still busy with the previous transfer.
const BUSY_FN: u32 = 0x7504;
/// Fetches a frame from image memory: a0 = address.
const FETCH_FN: u32 = 0x2001_60AC;
const RETURN_ADDR: u32 = 0x1_FFF0;
const FIRST_PAGE: u32 = 0x26;

/// Advances time and returns the next `n` fetched frames (counted from the first).
fn fetched_frames(cpu: &mut Cpu, n: usize) -> Result<Vec<u32>, Stop> {
    let mut v = Vec::new();
    for _ in 0..200 {
        if v.len() == n {
            return Ok(v);
        }
        cpu.write8(0x8_0C29, 0x7F)?; // animation timer: the delay has already elapsed
        let tx = cpu.read8(0x8_0E10)?;
        cpu.write8(0x8_0E10, tx & !0x10)?; // the previous frame has already gone to the screen
        cpu.pc = ANIMATE_FN;
        cpu.x[1] = RETURN_ADDR;
        loop {
            match cpu.run_until(&[RETURN_ADDR, BUSY_FN, FETCH_FN], &[])? {
                BUSY_FN => cpu.x[10] = 0,
                FETCH_FN => v.push((cpu.x[10] >> 16) - FIRST_PAGE),
                _ => break,
            }
            cpu.pc = cpu.x[1];
        }
    }
    Err(Stop::Error(format!(
        "the animation did not fetch frames: {v:?}"
    )))
}

pub fn run_tests(cpu: &mut Cpu) -> Result<(), Stop> {
    let config = |cpu: &mut Cpu| {
        (0..64)
            .map(|i| cpu.read8(CONFIG + i))
            .collect::<Result<Vec<_>, _>>()
    };
    let flash = cpu.flash.mem.clone();

    let r = via(cpu, &[4, 0])?;
    let c = config(cpu)?;
    assert_eq!(r[..7], [4, 0, b'K', b'S', 9, 255, 1]);
    assert_eq!(r[12], 0x3F, "features 2 (v9)");
    assert_eq!(r[7..12], [c[0x21], c[0x22], c[0x2E], c[0x2B], c[0x2C]]);

    // (mode, q0, q1, delay) -> frames that must appear, in order
    for (mode, q0, q1, delay) in [
        (1u8, 3u8, 2u8, 100u16),
        (2, 3, 2, 60),
        (2, 34, 1, 1000),
        (2, 89, 1, 60),
        (1, 89, 1, 300),
        (2, 4, 12, 80),
    ] {
        let before = config(cpu)?;
        let [a, b] = delay.to_le_bytes();
        let r = via(cpu, &[4, 1, mode, q0, q1, a, b])?;
        assert_eq!(r[..3], [4, 1, 0]);
        let mut expected_cfg = before;
        for (i, v) in [(0x21, mode), (0x22, q0), (0x2E, q1), (0x2B, a), (0x2C, b)] {
            expected_cfg[i] = v;
        }
        assert_eq!(config(cpu)?, expected_cfg, "changed another config byte");
        let (start, n) = if mode == 1 { (0, q0) } else { (q0, q1) };
        let rounds = usize::from(n) + 2;
        let expected: Vec<u32> = (0..rounds)
            .map(|i| u32::from(start) + (i % usize::from(n)) as u32)
            .collect();
        assert_eq!(
            fetched_frames(cpu, rounds)?,
            expected,
            "mode {mode}, {q0}/{q1}"
        );
    }

    let before = config(cpu)?;
    for bad in [
        [4, 1, 3, 1, 1, 100, 0],
        [4, 1, 1, 0, 1, 100, 0],
        [4, 1, 1, 1, 0, 100, 0],
        [4, 1, 1, 90, 1, 100, 0],
        [4, 1, 1, 200, 100, 100, 0],
        [4, 1, 1, 1, 1, 59, 0],
        [4, 1, 255, 255, 255, 255, 255],
    ] {
        assert_eq!(via(cpu, &bad)?[..3], [4, 1, 1], "accepted {bad:?}");
    }
    let r = via(cpu, &[4, 9])?;
    assert_eq!((r[0], r[2]), (1, 9));
    assert_eq!(config(cpu)?, before);
    assert!(cpu.flash.mem == flash, "wrote to flash");
    println!("screen switch over 2.4G: correct frames in 6 switches; 8 bad requests refused; nothing written");
    Ok(())
}
