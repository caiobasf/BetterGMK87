//! The original clock: which images the firmware fetches from image memory and where it places them on the screen.
//!
//! Runs the real animation code in clock mode, with the copy of the system images standing in for
//! the image memory. Each fetch (`0x200160AC`: address, size) and each rectangle sent to the LCD
//! (`0x20007514`: x0, y0, x1, y1) is logged.

use crate::cpu::{Cpu, Stop};
use crate::DELAY;

const GP: u32 = 0x8_0800;
const CONFIG: u32 = GP - 736;
const ANIMATE_FN: u32 = 0x767C;
const FETCH_FN: u32 = 0x2001_60AC;
const DMA_END_FN: u32 = 0x2000_FD5C;
const LCD: u32 = 0x7464;
const REDRAW_FN: u32 = 0x2001_D1FC;
const FRAME_BUF: u32 = 0x8_251C;
const DMA: u32 = GP + 1452;
const RETURN_ADDR: u32 = 0x1_FFF0;
/// Time read from the chip clock: +1 minute, +2 hour, +3 day, +5 month.
const TIME_ADDR: u32 = GP + 1668;
/// Reads the chip clock (I2C) into `TIME_ADDR`: skipped, so the time is the test's.
const READ_RTC_FN: u32 = 0x2001_1E5C;

#[derive(Debug, PartialEq)]
pub enum Step {
    Fetch(u32, u32),
    Lcd([u32; 4]),
}

/// Enables clock mode and logs the fetches and draws until the screen stops changing.
pub fn run(
    cpu: &mut Cpu,
    system: &[u8],
    time: [u8; 4],
    extra: &[(u32, u8)],
) -> Result<Vec<Step>, Stop> {
    cpu.loose = true;
    cpu.write8(CONFIG + 33, 0)?; // screen mode: clock
    for (o, v) in [(1039u32, 2u8), (1068, 60), (1502, 0), (1453, 0)] {
        cpu.write8(GP + o, v)?;
    }
    let [h, m, d, month] = time;
    for (o, v) in [(1, m), (2, h), (3, d), (5, month)] {
        cpu.write8(TIME_ADDR + o, v)?;
    }
    for &(a, v) in extra {
        cpu.write8(a, v)?;
    }
    cpu.write8(DMA, 0)?;
    cpu.pc = REDRAW_FN;
    cpu.x[1] = RETURN_ADDR;
    cpu.run(RETURN_ADDR, &[DELAY])?;
    let mut v = Vec::new();
    let mut idle = 0;
    for _ in 0..400 {
        let before = v.len();
        cpu.pc = ANIMATE_FN;
        cpu.x[1] = RETURN_ADDR;
        loop {
            match cpu.run_until(
                &[RETURN_ADDR, FETCH_FN, LCD, DMA_END_FN],
                &[DELAY, READ_RTC_FN],
            )? {
                RETURN_ADDR => break,
                FETCH_FN => {
                    let (a, n) = (cpu.x[10], cpu.x[11]);
                    v.push(Step::Fetch(a, n));
                    for i in 0..n {
                        let b = system.get((a + i) as usize).copied().unwrap_or(0xFF);
                        cpu.write8(FRAME_BUF + i, b)?;
                    }
                    cpu.write8(DMA, 0xFF)?; // the read finished
                }
                LCD => {
                    assert_eq!(cpu.x[14], FRAME_BUF + 8, "drawing outside the buffer");
                    v.push(Step::Lcd([cpu.x[10], cpu.x[11], cpu.x[12], cpu.x[13]]));
                }
                _ => {}
            }
            cpu.pc = cpu.x[1];
        }
        idle = if v.len() == before { idle + 1 } else { 0 };
        if idle > 20 {
            return Ok(v);
        }
    }
    Err(Stop::Error("the clock did not stop drawing".into()))
}

fn header(s: &[u8], a: u32) -> [u32; 4] {
    std::array::from_fn(|i| {
        u32::from(u16::from_be_bytes([
            s[a as usize + 2 * i],
            s[a as usize + 2 * i + 1],
        ]))
    })
}

/// Shows the map and checks it: each fetch is drawn at the header's position (plus the digit's offset).
pub fn show_map(cpu: &mut Cpu, system: &[u8]) -> Result<(), String> {
    let e = |x: Stop| format!("{x:?}");
    let steps = run(cpu, system, [13, 47, 25, 12], &[]).map_err(e)?;
    let mut last = None;
    for p in &steps {
        match *p {
            Step::Fetch(a, n) => {
                last = Some(a);
                println!(
                    "fetch {a:#07x}, {n:#06x} bytes, header {:?}",
                    header(system, a)
                );
            }
            Step::Lcd(r) => {
                let a = last.ok_or("drawing without a fetch")?;
                let c = header(system, a);
                let dx = r[0] - c[0];
                assert_eq!(
                    [r[1], r[2] - dx, r[3]],
                    [c[1], c[2], c[3]],
                    "did not use the header"
                );
                println!("    LCD {r:?} (x + {dx})");
            }
        }
    }
    Ok(())
}

/// Changed headers: the drawing follows; corrupted headers don't reach the LCD (v7 only).
pub fn check_headers(cpu: &mut Cpu, system: &[u8], v7: bool) -> Result<(), String> {
    let e = |x: Stop| format!("{x:?}");
    let digits = 0x1_EDB0u32;
    let patched = |hdr: [u16; 4]| {
        let mut s = system.to_vec();
        for k in 0..10 {
            for (i, c) in hdr.iter().enumerate() {
                s[(digits + k * 0xE08) as usize + 2 * i..][..2].copy_from_slice(&c.to_be_bytes());
            }
        }
        s
    };
    let digit_lcd = |p: &[Step]| -> Vec<[u32; 4]> {
        let mut last = 0;
        p.iter()
            .filter_map(|x| match *x {
                Step::Fetch(a, _) => {
                    last = a;
                    None
                }
                Step::Lcd(r) if (digits..digits + 10 * 0xE08).contains(&last) => Some(r),
                Step::Lcd(_) => None,
            })
            .collect()
    };
    // The 4 digits 10 px to the right and 20 px down: same size, different place.
    let p = run(cpu, &patched([26, 68, 58, 124]), [13, 47, 25, 12], &[]).map_err(e)?;
    let r = digit_lcd(&p);
    assert_eq!(
        r,
        [
            [26, 68, 58, 124],
            [58, 68, 90, 124],
            [106, 68, 138, 124],
            [138, 68, 170, 124]
        ]
    );
    println!("digit header changed: all 4 went to the new place ({r:?})");
    for (name, c) in [
        ("erased (FF)", [0xFFFF; 4]),
        ("x1 > 240", [200, 48, 232, 104]), // the last digit goes to 344
        ("y1 > 135", [16, 100, 48, 156]),
        ("x0 = x1", [16, 48, 16, 104]),
        ("y0 > y1", [16, 104, 48, 48]),
    ] {
        let p = run(cpu, &patched(c), [13, 47, 25, 12], &[]).map_err(e)?;
        let r = digit_lcd(&p);
        let outside = r
            .iter()
            .filter(|q| !(q[0] < q[2] && q[2] <= 240 && q[1] < q[3] && q[3] <= 135))
            .count();
        let others = p.iter().filter(|x| matches!(x, Step::Lcd(_))).count() - r.len();
        println!("header {name}: {} drawings on the LCD, {outside} off screen; the other items: {others} drawings", r.len());
        if v7 {
            assert_eq!(others, 10, "{name}: the clock stopped");
        }
        if v7 {
            assert_eq!(outside, 0, "{name}: reached the LCD");
        }
    }
    Ok(())
}
