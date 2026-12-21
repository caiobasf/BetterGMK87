//! v9: battery (`04 28`).
//! v8: settings saved in the chip's flash (`04 23` save, `04 24` state, `04 25` erase), applied at
//! power-up; time on the clock (`04 26`); macros and keys read and written in RAM (VIA 0x0E, 0x0F,
//! 0x10, 0x12).

use crate::confirm::CONFIRM;
use crate::cpu::{Cpu, Stop};
use crate::flash::{random, Flash, Phase};
use crate::{crc, fake_old, via, Scenario, BANK_SIZE, CLOCK_FN, DELAY, SYS_INIT};

const SAVED: [usize; 2] = [0xC_0000, 0xC_1000];
const CONFIG: u32 = 0x8_0520;
/// (RAM address, size), in record order.
const REGIONS: [(u32, usize); 4] = [
    (CONFIG, 64),
    (0x8_05AC, 384),
    (0x8_073C, 960),
    (0x8_0E94, 512),
];
const DATA_LEN: usize = 1920;
const RTC: u32 = 0x2001_1CB8;
/// Config fields that are restored at power-up, if valid.
const RESTORED: [usize; 19] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46,
];
const WHITE: usize = 47;

fn describe(p: Stop) -> String {
    match p {
        Stop::PowerCut => "cut".into(),
        Stop::Error(e) => e,
    }
}

/// What gets saved, read from RAM.
fn ram(cpu: &mut Cpu) -> Result<Vec<u8>, Stop> {
    let mut v = Vec::new();
    for (a, n) in REGIONS {
        for i in 0..n as u32 {
            v.push(cpu.read8(a + i)?);
        }
    }
    Ok(v)
}

fn write_ram(cpu: &mut Cpu, a: u32, d: &[u8]) -> Result<(), Stop> {
    d.iter()
        .enumerate()
        .try_for_each(|(i, &b)| cpu.write8(a + i as u32, b))
}

/// RAM config before the config routine: a recognizable pattern, VIA protocol 11.
fn default_config() -> Vec<u8> {
    (0..64).map(|i| if i == 49 { 11 } else { 0x77 }).collect()
}

/// Boots the (confirmed) image and runs the config routine, which the firmware calls after the hook.
fn boot(f: &mut Flash) -> Result<Cpu<'_>, Stop> {
    let mut cpu = Cpu::new(f, BANK_SIZE as u32);
    cpu.run(CLOCK_FN, &[SYS_INIT])?;
    cpu.loose = true; // chip clock, which image upload and the lights read
    write_ram(&mut cpu, CONFIG, &default_config())?;
    cpu.pc = 0x2001_008C;
    cpu.x[1] = 0x1_FFF0;
    cpu.run(0x1_FFF0, &[DELAY])?;
    Ok(cpu)
}

/// Record as the firmware writes it: 16-byte header followed by the data.
fn record(seq: u32, data: &[u8]) -> Vec<u8> {
    let mut r = b"G87S".to_vec();
    r.extend([1, 0, 0x80, 7]);
    r.extend(seq.to_le_bytes());
    let c = crc(data, crc(&r[4..12], u32::MAX));
    r.extend(c.to_le_bytes());
    r.extend(data);
    r
}

/// VIA request that may call the chip clock routine (I2C, which the simulator lacks): the call
/// is recorded with the config's time at that instant, and returns without doing anything.
fn via_rtc(cpu: &mut Cpu, request: &[u8]) -> Result<(Vec<u8>, Vec<[u8; 7]>), Stop> {
    for i in 0..32 {
        cpu.write8(0x9_2244 + i as u32, request.get(i).copied().unwrap_or(0))?;
    }
    cpu.write8(0x8_0C0F, 1)?; // the handler is the same on the cable and on 2.4G
    cpu.write8(0x8_0DC2, 1)?;
    cpu.pc = 0x2001_B88C;
    cpu.x[1] = 0x1_FFF0;
    let mut calls = Vec::new();
    while cpu.run_until(&[0x1_FFF0, RTC], &[])? != 0x1_FFF0 {
        let mut h = [0; 7];
        for (i, v) in h.iter_mut().enumerate() {
            *v = cpu.read8(CONFIG + 35 + i as u32)?;
        }
        calls.push(h);
        cpu.pc = cpu.x[1];
    }
    assert_eq!(cpu.read8(0x8_0DC2)?, 2, "response not marked for sending");
    Ok((
        (0..32)
            .map(|i| cpu.read8(0x9_2244 + i))
            .collect::<Result<_, _>>()?,
        calls,
    ))
}

fn seq(r: &[u8], from_pos: usize) -> u32 {
    u32::from_le_bytes(r[from_pos..from_pos + 4].try_into().unwrap())
}

/// Changes everything that gets saved, through the commands (and some config bytes directly in RAM).
fn change_everything(cpu: &mut Cpu, s: &mut u64) -> Result<(), String> {
    let p = |cpu: &mut Cpu, q: &[u8]| via(cpu, q).map_err(describe);
    // Lights (per-key color), side LED, key colors, screen.
    assert_eq!(p(cpu, &[4, 0x1D, 0, 0, 0, 0x55, 7, 2, 1, 33, 9])?[4], 0);
    assert_eq!(p(cpu, &[4, 0x1F, 0, 0, 0, 2, 5, 1, 4])?[4], 0);
    for led in (0..85).step_by(9) {
        let mut q = vec![4, 0x1C, led, 9.min(85 - led), 0];
        q.extend((0..27).map(|_| random(s) as u8));
        assert_eq!(p(cpu, &q)?[4], 0);
    }
    assert_eq!(p(cpu, &[4, 1, 2, 5, 7, 120, 0])?[2], 0);
    // Keys: one per layer, through VIA 0x05 (layer, row, column, code).
    for layer in 0..4u8 {
        let pos = 10 + 13 * layer;
        p(
            cpu,
            &[5, layer, pos / 15, pos % 15, 0x40 + layer, random(s) as u8],
        )?;
    }
    // Macros: 512 bytes through 0x0F, 28 at a time.
    for pos in (0..512u16).step_by(28) {
        let n = 28.min(512 - pos) as u8;
        let mut q = vec![0x0F, (pos >> 8) as u8, pos as u8, n];
        q.extend((0..n).map(|_| random(s) as u8));
        p(cpu, &q)?;
    }
    // Bytes that must never be restored from flash: identification, Win lock, time, VIA protocol.
    for (i, v) in [
        (0, 0x33),
        (21, 1),
        (35, 0x59),
        (41, 0x99),
        (49, 9),
        (60, 0xAB),
    ] {
        cpu.write8(CONFIG + i, v).map_err(describe)?;
    }
    cpu.write8(CONFIG + 27, 0).map_err(describe)?; // regular F row
    Ok(())
}

/// The record stores the config with only the settings fields; the rest goes as 0.
fn masked(d: &[u8]) -> Vec<u8> {
    let mut v = d.to_vec();
    for (i, b) in v[..64].iter_mut().enumerate() {
        if !(RESTORED.contains(&i) || i == WHITE) {
            *b = 0;
        }
    }
    v
}

/// What RAM should contain after booting with `saved` stored.
fn expected_after_boot(saved: &[u8], unsaved: &[u8]) -> Vec<u8> {
    let mut e = saved.to_vec();
    let defaults = default_config();
    for i in 0..64 {
        e[i] = if RESTORED.contains(&i) || i == WHITE {
            saved[i]
        } else {
            unsaved.get(i).copied().unwrap_or(defaults[i])
        };
    }
    e
}

pub fn run_tests(new_fw: &[u8]) -> Result<(), String> {
    let c = Scenario {
        new_fw: new_fw.to_vec(),
        old_fw: fake_old(0x3A34, 21),
        new_at: BANK_SIZE,
        prefers: BANK_SIZE,
    };
    let (mut f, r) = c.request(c.just_updated(), &CONFIRM, None)?;
    assert_eq!(r, Some(0));
    f.mem[SAVED[0]..SAVED[1] + 0x1000].fill(0xFF);
    // From here on, flash may only change in the two settings sectors.
    let base = Flash::new(f.mem.clone());
    let new_flash = |mem: &[u8]| {
        let mut f = Flash::new(mem.to_vec());
        #[allow(clippy::single_range_in_vec_init)]
        {
            f.allowed = vec![SAVED[0]..SAVED[1] + 0x1000];
        }
        f
    };
    let mut s = 0x5A1_7E5;

    // Nothing saved: as before (macros of the 1st record at 0x8A000).
    let mut f = new_flash(&base.mem);
    let mut cpu = boot(&mut f).map_err(describe)?;
    let unsaved = ram(&mut cpu).map_err(describe)?;
    assert!(unsaved[DATA_LEN - 512..] == base.mem[0x8_A000..0x8_A200]);
    let r = via(&mut cpu, &[4, 0x24]).map_err(describe)?;
    assert_eq!((r[4], r[5], r[13]), (0, 0, 0));

    // v9: battery (04 28) returns the firmware's battery-icon variables, without touching them.
    let gp = cpu.x[3];
    for (level, charge) in [(87u8, 0u8), (5, 1), (100, 2), (0, 0)] {
        cpu.write8(gp + 1068, level).map_err(describe)?;
        cpu.write8(gp + 1502, charge).map_err(describe)?;
        let r = via(&mut cpu, &[4, 0x28]).map_err(describe)?;
        assert_eq!(
            r[..7],
            [4, 0x28, 0, 0, 0, level, charge],
            "battery {level}% charge {charge}"
        );
        assert_eq!(cpu.read8(gp + 1068).map_err(describe)?, level);
        assert_eq!(cpu.read8(gp + 1502).map_err(describe)?, charge);
    }

    // Macros and keys through RAM (0x0E, 0x0F, 0x10, 0x12).
    change_everything(&mut cpu, &mut s)?;
    let current = ram(&mut cpu).map_err(describe)?;
    for (cmd, base_ram, n, from_pos) in [
        (0x0E, 0x8_0E94u32, 512u16, DATA_LEN - 512),
        (0x12, 0x8_073C, 960, 448),
    ] {
        for pos in (0..n).step_by(28) {
            let k = 28.min(n - pos) as u8;
            let r = via(&mut cpu, &[cmd, (pos >> 8) as u8, pos as u8, k]).map_err(describe)?;
            assert!(
                r[4..4 + k as usize] == current[from_pos + pos as usize..][..k as usize],
                "{cmd:#x} {pos}"
            );
        }
        let _ = base_ram;
    }
    // Out of bounds: it only responds, nothing changes.
    for q in [
        &[0x0F, 1, 0xF0, 28, 1, 2, 3][..],
        &[0x0F, 0, 0, 29, 1],
        &[0x0E, 2, 0, 1],
        &[0x12, 3, 0xC0, 1],
    ] {
        via(&mut cpu, q).map_err(describe)?;
        assert!(ram(&mut cpu).map_err(describe)? == current, "{q:?}");
    }
    via(&mut cpu, &[0x10]).map_err(describe)?;
    assert!(
        ram(&mut cpu).map_err(describe)?[DATA_LEN - 512..]
            .iter()
            .all(|&b| b == 0),
        "0x10 did not zero the macros"
    );
    write_ram(&mut cpu, 0x8_0E94, &current[DATA_LEN - 512..]).map_err(describe)?;

    // Wrong keyword, or during an image upload: rejected, nothing written.
    for q in [
        &[4, 0x23, b'S', b'A', b'X'][..],
        &[4, 0x25, b'A', b'P', b'X'],
        &[4, 0x23, 0, 0, 0],
    ] {
        assert_eq!(via(&mut cpu, q).map_err(describe)?[4], 1);
    }
    write_ram(&mut cpu, 0x9_3000, &[1, 0, 0, 0]).map_err(describe)?;
    assert_eq!(
        via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(describe)?[4],
        1
    );
    write_ram(&mut cpu, 0x9_3000, &[0; 4]).map_err(describe)?;
    assert_eq!(cpu.flash.operations, 0);

    // Save: sector A, sequence 1; the record is the expected one, byte for byte.
    let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(describe)?;
    assert_eq!((r[4], seq(&r, 5), r[9]), (0, 1, 0));
    let ops_save = cpu.flash.operations;
    let reg = record(1, &masked(&current));
    assert!(
        cpu.flash.mem[SAVED[0]..][..reg.len()] == reg[..],
        "record differs from expected"
    );
    let r = via(&mut cpu, &[4, 0x24]).map_err(describe)?;
    assert_eq!(
        (r[4], r[5], seq(&r, 6), r[10], r[11], r[12], r[13]),
        (0, 1, 1, 1, 0x80, 7, 1)
    );
    // Again, changing nothing: nothing is written.
    let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(describe)?;
    assert_eq!(
        (r[4], seq(&r, 5), r[9], cpu.flash.operations),
        (0, 1, 1, ops_save)
    );
    drop(cpu);

    // At power-up: the saved data comes back, except the config bytes that are not settings.
    let mut cpu = boot(&mut f).map_err(describe)?;
    let restored = ram(&mut cpu).map_err(describe)?;
    assert!(
        restored == expected_after_boot(&current, &unsaved),
        "did not apply the saved data as it should"
    );
    assert_eq!(
        [0, 21, 35, 41, 49, 60].map(|i| restored[i]),
        [0, 21, 35, 41, 49, 60].map(|i| unsaved[i])
    );
    assert_eq!(restored[49], 11, "VIA protocol");
    // Bytes outside the settings (time, protocol) don't count: RAM still counts as "equal to saved".
    cpu.write8(CONFIG + 36, 0x42).map_err(describe)?;
    assert_eq!(via(&mut cpu, &[4, 0x24]).map_err(describe)?[13], 1);

    // Alternates sectors: 2 in B, 3 in A.
    for (n, sector) in [(2, 1), (3, 0)] {
        cpu.write8(0x8_05AC, n as u8).map_err(describe)?;
        let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(describe)?;
        assert_eq!((r[4], seq(&r, 5)), (0, n));
        assert_eq!(via(&mut cpu, &[4, 0x24]).map_err(describe)?[5], sector + 1);
    }
    drop(cpu);
    let three = f.mem.clone();

    // Power cuts at each operation of a save, with the newest in A and then in B.
    const SEED: u64 = 0xD1CE_5EED;
    let mut cuts = 0;
    for start_mem in [three.clone(), {
        let mut f = new_flash(&three);
        let mut cpu = boot(&mut f).map_err(describe)?;
        cpu.write8(0x8_05AC, 4).map_err(describe)?;
        assert_eq!(
            via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(describe)?[4],
            0
        );
        drop(cpu);
        f.mem
    }] {
        let (before, after, ops) = {
            let mut f = new_flash(&start_mem);
            let mut cpu = boot(&mut f).map_err(describe)?;
            let before = ram(&mut cpu).map_err(describe)?;
            change_everything(&mut cpu, &mut SEED.clone())?;
            let after = expected_after_boot(&ram(&mut cpu).map_err(describe)?, &unsaved);
            let before = expected_after_boot(&before, &unsaved);
            let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(describe)?;
            assert_eq!(r[4], 0);
            (before, after, cpu.flash.operations)
        };
        for op in 0..ops {
            for phase in [Phase::Before, Phase::During, Phase::During, Phase::After] {
                let mut f = new_flash(&start_mem);
                let mut cpu = boot(&mut f).map_err(describe)?;
                change_everything(&mut cpu, &mut SEED.clone())?;
                cpu.flash.cut = Some((op, phase, random(&mut s)));
                match via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']) {
                    Err(Stop::PowerCut) => {}
                    r => return Err(format!("operation {op} {phase:?}: did not cut ({r:?})")),
                }
                drop(cpu);
                // Power lost: flash restarts (no half-done operation, no cut marked).
                let mut f = new_flash(&f.mem);
                let mut cpu = boot(&mut f).map_err(describe)?;
                let v = ram(&mut cpu).map_err(describe)?;
                assert!(
                    v == before || v == after,
                    "operation {op} {phase:?}: mixed RAM at power-up"
                );
                cuts += 1;
            }
        }
    }

    // Corrupted record: the other one is used; both corrupted: as if nothing were saved.
    let mut m = three.clone();
    m[SAVED[0] + 16 + 700] ^= 0x20; // the newest (3, in A)
    let mut f = new_flash(&m);
    let mut cpu = boot(&mut f).map_err(describe)?;
    let r = via(&mut cpu, &[4, 0x24]).map_err(describe)?;
    assert_eq!(
        (r[5], seq(&r, 6)),
        (2, 2),
        "did not fall back to the other sector"
    );
    drop(cpu);
    m[SAVED[1] + 12] ^= 1; // B's CRC
    let mut f = new_flash(&m);
    let mut cpu = boot(&mut f).map_err(describe)?;
    assert!(
        ram(&mut cpu).map_err(describe)? == unsaved,
        "corrupted record was applied"
    );
    assert_eq!(via(&mut cpu, &[4, 0x24]).map_err(describe)?[5], 0);
    drop(cpu);

    // Config with invalid fields (and a correct CRC): only the valid ones are restored.
    let mut d = current.clone();
    for (i, v) in [(1, 30), (2, 12), (27, 5), (28, 9), (29, 10), (33, 4)] {
        d[i] = v;
    }
    let mut m = base.mem.clone();
    let reg = record(9, &d);
    m[SAVED[1]..][..reg.len()].copy_from_slice(&reg);
    let mut f = new_flash(&m);
    let mut cpu = boot(&mut f).map_err(describe)?;
    let v = ram(&mut cpu).map_err(describe)?;
    for i in [1, 2, 27, 28, 29, 33, 34, 43, 44, 46] {
        assert_eq!(
            v[i], unsaved[i],
            "invalid field {i} applied (or screen half-applied)"
        );
    }
    for i in [3, 4, 5, 6, 7, 8, 9, 31, 32, 47] {
        assert_eq!(v[i], d[i], "valid field {i} not applied");
    }
    assert!(v[64..] == d[64..]);
    drop(cpu);

    // Erase: both sectors; on reboot, as if nothing were saved. Cuts midway: never the older one.
    let mut f = new_flash(&three);
    let mut cpu = boot(&mut f).map_err(describe)?;
    assert_eq!(
        via(&mut cpu, &[4, 0x25, b'A', b'P', b'G']).map_err(describe)?[4],
        0
    );
    let ops_erase = cpu.flash.operations;
    assert!(cpu.flash.mem[SAVED[0]..SAVED[1] + 0x1000]
        .iter()
        .all(|&b| b == 0xFF));
    drop(cpu);
    let mut cpu = boot(&mut f).map_err(describe)?;
    assert!(ram(&mut cpu).map_err(describe)? == unsaved);
    drop(cpu);
    let mut f = new_flash(&three);
    let three_ram = ram(&mut boot(&mut f).map_err(describe)?).map_err(describe)?;
    for op in 0..ops_erase {
        for phase in [Phase::Before, Phase::During, Phase::After] {
            let mut f = new_flash(&three);
            let mut cpu = boot(&mut f).map_err(describe)?;
            cpu.flash.cut = Some((op, phase, random(&mut s)));
            assert!(matches!(
                via(&mut cpu, &[4, 0x25, b'A', b'P', b'G']),
                Err(Stop::PowerCut)
            ));
            drop(cpu);
            let mut f = new_flash(&f.mem);
            let v = ram(&mut boot(&mut f).map_err(describe)?).map_err(describe)?;
            assert!(
                v == three_ram || v == unsaved,
                "erase, operation {op} {phase:?}: an old saved record came back"
            );
            cuts += 1;
        }
    }

    // Time: writes config 35-41 and calls the clock routine once; invalid, nothing.
    let mut f = new_flash(&base.mem);
    let mut cpu = boot(&mut f).map_err(describe)?;
    let time = [0x30, 0x45, 0x13, 3, 0x17, 0x12, 0x26];
    let mut q = vec![4, 0x26];
    q.extend(time);
    let (r, calls) = via_rtc(&mut cpu, &q).map_err(describe)?;
    assert_eq!((r[4], calls), (0, vec![time]));
    let mut invalid_count = 0;
    for (i, v) in [
        (0, 0x60),
        (0, 0x0A),
        (1, 0x5A),
        (2, 0x24),
        (3, 7),
        (4, 0),
        (4, 0x32),
        (5, 0),
        (5, 0x13),
        (6, 0x9A),
    ] {
        let mut h = time;
        h[i] = v;
        let mut q = vec![4, 0x26];
        q.extend(h);
        let (r, calls) = via_rtc(&mut cpu, &q).map_err(describe)?;
        assert_eq!((r[4], calls.len()), (1, 0), "invalid time accepted: {h:x?}");
        invalid_count += 1;
    }
    for i in 0..7 {
        assert_eq!(
            cpu.read8(CONFIG + 35 + i).map_err(describe)?,
            time[i as usize]
        );
    }
    for (i, v) in [
        (0, 0),
        (1, 0x59),
        (2, 0x23),
        (3, 6),
        (4, 0x31),
        (5, 1),
        (6, 0x99),
    ] {
        let mut h = time;
        h[i] = v;
        let mut q = vec![4, 0x26];
        q.extend(h);
        let (r, calls) = via_rtc(&mut cpu, &q).map_err(describe)?;
        assert_eq!((r[4], calls), (0, vec![h]));
    }
    assert_eq!(cpu.flash.operations, 0);
    println!(
        "saved settings: config (valid fields only), 85 colors, 4 layers and macros come back at power-up; the rest of the config does not; saving without changes does not write; {ops_save} operations per save, alternating sectors; {cuts} cuts (save and erase) without mixed RAM or an old saved record; corrupted record ignored; flash only changes in 0xC0000-0xC1FFF"
    );
    println!("macros and keys through RAM (0x0E/0x0F/0x10/0x12), limits respected; time: 04 26 writes config 35-41 and calls the clock routine (0x20011CB8) once; {invalid_count} invalid times refused");
    Ok(())
}
