//! Runs the firmware's lighting effects and records the colors of the 85 LEDs at each step, for the app's preview.

use crate::cpu::{Cpu, Stop};
use crate::DELAY;

const GP: u32 = 0x8_0800;
const CONFIG: u32 = GP - 736;
const LEDS: u32 = GP + 5076;
const SWITCH_FN: u32 = 0x2000_CF70;
const KEYS_FN: u32 = 0x2000_B9EC;
const STEP_FN: u32 = 0x2000_D25C;
/// Time count the effect waits to exceed the speed threshold.
const TIME_COUNT: u32 = GP + 1621;
const N: u32 = 85;
const EVERY_KEY: usize = 260;
/// Time units per effect, and how many units apart to record a frame.
const DURATION: usize = 4800;
const SAMPLE_EVERY: usize = 24;
const RETURN_ADDR: u32 = 0x1_FFF0;

fn call(cpu: &mut Cpu, pc: u32) -> Result<(), Stop> {
    cpu.pc = pc;
    cpu.x[1] = RETURN_ADDR;
    cpu.run(RETURN_ADDR, &[DELAY]).map(|_| ())
}

/// Configures the lights and returns `frames` readings, one per time unit.
pub fn effect(cpu: &mut Cpu, overrides: &[(u32, u8)], frames: usize) -> Result<Vec<Vec<u8>>, Stop> {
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
    cpu.write8(TIME_COUNT, 0)?;
    for c in 0..24 {
        for base in [4940, 4964, 4988] {
            cpu.write8(GP + base + c, 0)?;
        }
    }
    // Per-key color (mode 0x55): a gradient to check the ordering.
    for i in 0..N {
        for (k, v) in [(i * 3) as u8, 0, 255 - (i * 3) as u8]
            .into_iter()
            .enumerate()
        {
            cpu.write8(GP - 596 + 3 * i + k as u32, v)?;
        }
    }
    for i in 0..264 {
        cpu.write8(LEDS + i, 0)?;
    }
    call(cpu, SWITCH_FN)?;
    let mut v = Vec::new();
    for _ in 0..frames {
        // Counters that the firmware's timer interrupt increments.
        for o in [1621, 1642, 1620, 1585] {
            let t = cpu.read8(GP + o)?;
            cpu.write8(GP + o, t.saturating_add(1))?;
        }
        for o in [1623, 1624] {
            let t = cpu.read8(GP + o)?;
            cpu.write8(GP + o, t.wrapping_add(1))?;
        }
        // Simulated key presses: one every `EVERY_KEY` steps.
        let (n, row) = (v.len() % EVERY_KEY, (v.len() / EVERY_KEY) as u32);
        let (col, bit) = (row * 7 % 14, 1u8 << (row * 3 % 5));
        if n == 5 || n == 45 {
            for base in [4940, 4988] {
                cpu.write8(GP + base + col, if n == 5 { bit } else { 0 })?;
            }
            cpu.x[10] = col;
            call(cpu, KEYS_FN)?;
        }
        call(cpu, STEP_FN)?;
        v.push(
            (0..3 * N)
                .map(|i| cpu.read8(LEDS + i))
                .collect::<Result<_, _>>()?,
        );
    }
    Ok(v)
}

/// Writes one frame every `SAMPLE_EVERY` steps to a file: 19 effects plus the per-key color one × frames × 85 LEDs × RGB.
pub fn explore(cpu: &mut Cpu, output: &str, speed: u8, rainbow: u8, hue: u8) -> Result<(), String> {
    let mut all_frames = Vec::new();
    for e in (0..19u8).chain([0x55]) {
        let q = effect(
            cpu,
            &[
                (1, e),
                (2, 9),
                (3, speed),
                (4, 0),
                (5, rainbow),
                (6, 255),
                (7, 0),
                (8, 0),
                (9, hue),
                (45, 0),
                (47, 0),
            ],
            DURATION,
        )
        .map_err(|x| format!("effect {e}: {x:?}"))?;
        let changes = q.windows(2).filter(|w| w[0] != w[1]).count();
        println!(
            "effect {e:2}: {changes} changes; max {:?}",
            q.iter().flatten().max()
        );
        all_frames.extend(q.into_iter().step_by(SAMPLE_EVERY).flatten());
    }
    std::fs::write(output, all_frames).map_err(|e| e.to_string())
}
