//! Side LED (below Page Down): the firmware's modes and the v7 requests `04 1F`/`04 20`.
//!
//! These are 3 RGB LEDs, numbers 85–87 in the color frame (`gp+5076`, table `0x20021574`). The config
//! uses bytes 28 (mode 0–6), 29 (brightness 0–9), 31 (rainbow, 0 or non-0) and 32 (color, index into
//! the 256-color table at `0x200211A4`).

use crate::cpu::{Cpu, Stop};
use crate::{via, DELAY};

const GP: u32 = 0x8_0800;
const CONFIG: u32 = GP - 736;
const LEDS: u32 = GP + 5076;
const STEP_FN: u32 = 0x2000_D25C;
const RESTART_FN: u32 = 0x2000_CF2C;
const RETURN_ADDR: u32 = 0x1_FFF0;

fn call(cpu: &mut Cpu, pc: u32) -> Result<(), Stop> {
    cpu.pc = pc;
    cpu.x[1] = RETURN_ADDR;
    cpu.run(RETURN_ADDR, &[DELAY]).map(|_| ())
}

/// Colors of the 3 side LEDs at each step, with the requested config.
fn run(cpu: &mut Cpu, overrides: &[(u32, u8)], steps: usize) -> Result<Vec<[[u8; 3]; 3]>, Stop> {
    cpu.loose = true;
    for &(i, v) in overrides {
        cpu.write8(CONFIG + i, v)?;
    }
    for (o, v) in [
        (1680, 100),
        (1453, 0),
        (1504, 0),
        (1386, 0),
        (1235, 0),
        (1039, 1),
        (1385, 0),
        (1384, 0),
    ] {
        cpu.write8(GP + o, v)?;
    }
    for i in 0..264 {
        cpu.write8(LEDS + i, 0)?;
    }
    call(cpu, RESTART_FN)?;
    let mut v = Vec::new();
    for _ in 0..steps {
        for o in [1621, 1642, 1620, 1585] {
            let t = cpu.read8(GP + o)?;
            cpu.write8(GP + o, t.saturating_add(1))?;
        }
        for o in [1623, 1624] {
            let t = cpu.read8(GP + o)?;
            cpu.write8(GP + o, t.wrapping_add(1))?;
        }
        call(cpu, STEP_FN)?;
        let mut q = [[0u8; 3]; 3];
        for (l, c) in q.iter_mut().enumerate() {
            for (k, b) in c.iter_mut().enumerate() {
                *b = cpu.read8(LEDS + 3 * (85 + l as u32) + k as u32)?;
            }
        }
        v.push(q);
    }
    Ok(v)
}

fn summary(q: &[[[u8; 3]; 3]]) -> String {
    let mut colors: Vec<[u8; 3]> = q.iter().flatten().copied().collect();
    colors.sort();
    colors.dedup();
    let all_equal = q.iter().all(|f| f[0] == f[1] && f[1] == f[2]);
    let changes = q.windows(2).filter(|w| w[0] != w[1]).count();
    let max_value = q.iter().flatten().flatten().max().copied().unwrap_or(0);
    let sample: Vec<String> = q
        .iter()
        .step_by(q.len() / 6)
        .take(6)
        .map(|f| format!("{:02x?}", f[0]))
        .collect();
    format!(
        "{:3} colors, {:4} changes, max {:3}, all 3 equal: {:5} | LED 85: {}",
        colors.len(),
        changes,
        max_value,
        all_equal,
        sample.join(" ")
    )
}

/// Shows what each mode does (only reads the firmware).
pub fn explore(cpu: &mut Cpu) -> Result<(), String> {
    let e = |x: Stop| format!("{x:?}");
    let base = [
        (1u32, 0u8),
        (2, 9),
        (3, 2),
        (5, 0),
        (29, 9),
        (30, 0),
        (32, 3),
    ];
    for mode in 0..=7u8 {
        for rainbow in [0u8, 0xFF] {
            let mut a = base.to_vec();
            a.extend([(28, mode), (31, rainbow)]);
            let q = run(cpu, &a, 3000).map_err(e)?;
            println!("mode {mode} rainbow {rainbow:3}: {}", summary(&q));
        }
    }
    // Byte 30 and the main effect: do they change anything?
    for mode in 0..=6u8 {
        let mut a = base.to_vec();
        a.extend([(28, mode), (31, 0)]);
        let q0 = run(cpu, &a, 1500).map_err(e)?;
        let mut b = a.clone();
        b.push((30, 7));
        let q1 = run(cpu, &b, 1500).map_err(e)?;
        let mut c = a.clone();
        c.extend([(1, 7), (3, 0)]);
        let q2 = run(cpu, &c, 1500).map_err(e)?;
        let mut d = a.clone();
        d.push((2, 3));
        let q3 = run(cpu, &d, 1500).map_err(e)?;
        let mut f = a.clone();
        f.push((29, 4));
        let q4 = run(cpu, &f, 1500).map_err(e)?;
        println!(
            "mode {mode}: does byte 30 change it? {}  main effect? {}  main brightness? {}  side brightness? {}",
            q0 != q1,
            q0 != q2,
            q0 != q3,
            q0 != q4
        );
    }
    // Colors: does byte 32 index the 256-color table?
    for color in [0u8, 1, 5, 7, 100, 255] {
        let mut a = base.to_vec();
        a.extend([(28, 3), (31, 0), (32, color), (2, 9)]);
        let q = run(cpu, &a, 300).map_err(e)?;
        let t = 0x2_11A4 + 3 * usize::from(color);
        println!(
            "mode 3 color {color:3}: LED {:02x?}, table {:02x?}",
            q[299][0],
            &cpu.flash.mem[0x4_0000 + t..][..3]
        );
    }
    Ok(())
}

/// v7 requests `04 1F` (set) and `04 20` (read).
pub fn run_tests(cpu: &mut Cpu) -> Result<(), String> {
    let e = |x: Stop| format!("{x:?}");
    let config = |cpu: &mut Cpu| {
        (0..64)
            .map(|i| cpu.read8(CONFIG + i))
            .collect::<Result<Vec<_>, _>>()
    };
    let flash = cpu.flash.mem.clone();
    for (mode, brightness, rainbow, color) in [
        (0u8, 9u8, 1u8, 0u8),
        (2, 5, 0, 200),
        (3, 0, 0, 7),
        (6, 9, 1, 255),
        (1, 1, 0, 3),
    ] {
        let before = config(cpu).map_err(e)?;
        let r = via(cpu, &[4, 0x1F, 0, 0, 0, mode, brightness, rainbow, color]).map_err(e)?;
        assert_eq!(
            r[..5],
            [4, 0x1F, 0, 0, 0],
            "refused {mode} {brightness} {rainbow} {color}"
        );
        let after = config(cpu).map_err(e)?;
        let mut expected = before.clone();
        (expected[28], expected[29], expected[31], expected[32]) =
            (mode, brightness, if rainbow == 1 { 0xFF } else { 0 }, color);
        assert_eq!(after, expected, "changed another config byte");
        let r = via(cpu, &[4, 0x20]).map_err(e)?;
        assert_eq!(r[4..9], [0, mode, brightness, rainbow, color]);
        // What the firmware draws after the adjustment is the same as what the requested config draws.
        let q = run(cpu, &[], 400).map_err(e)?;
        let p = run(
            cpu,
            &[
                (28, mode),
                (29, brightness),
                (31, expected[31]),
                (32, color),
            ],
            400,
        )
        .map_err(e)?;
        assert_eq!(q, p);
    }
    let before = config(cpu).map_err(e)?;
    for bad in [
        &[4, 0x1F, 0, 0, 0, 7, 0, 0, 0][..],
        &[4, 0x1F, 0, 0, 0, 0, 10, 0, 0],
        &[4, 0x1F, 0, 0, 0, 0, 0, 2, 0],
        &[4, 0x1F, 0, 0, 0, 255, 255, 255, 255],
    ] {
        assert_eq!(via(cpu, bad).map_err(e)?[4], 1, "accepted {bad:02x?}");
    }
    assert_eq!(
        config(cpu).map_err(e)?,
        before,
        "refused request changed the config"
    );
    assert!(cpu.flash.mem == flash, "touched the chip flash");
    println!("side LED: 5 settings checked in the config and in the drawing of LEDs 85-87; 4 invalid requests refused");
    Ok(())
}
