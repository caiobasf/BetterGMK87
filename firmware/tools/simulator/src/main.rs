//! Tests the image with automatic rollback, without a keyboard.
//!
//! usage: simulator ORIGINAL_V0111.bin IMAGE.bin
//!        simulator --update ORIGINAL_V0111.bin IMAGE.bin
//!
//!        simulator --images IMAGE.bin        (image upload only)
//!        simulator --ab V0111.bin IMAGE.bin  (A/B update only, generic rollback and saved settings)
//!        simulator --settings IMAGE.bin      (saved settings only, time, macros and keys)
//!
//! Exploration modes (they only print what the firmware does):
//!        simulator --lights IMAGE.bin OUTPUT.bin SPEED RAINBOW HUE   (lighting effects)
//!        simulator --clock IMAGE.bin SYSTEM.bin [--v7]               (original clock drawing)
//!        simulator --side IMAGE.bin [--v7]                           (side LED)
//!
//! `--update` uses the stock V0111 in the role of the firmware running on the keyboard and
//! flashes the image.
//!
//! Runs the image's real code, from the first byte until the hook finishes (only `sys_init`, which
//! touches the chip's clock, is skipped). In the power-cut tests, the "old" firmware is fake (with
//! whatever CRC32 is wanted); the real ones (V0105, V0111, v7) are read from `firmware/official` and
//! `firmware/project`, next to the V0111 passed in. From v8 on, any intact firmware in the other
//! bank works for the rollback.

mod ab;
mod clock;
mod confirm;
mod cpu;
mod flash;
mod image;
mod lights;
mod screen;
mod settings;
mod side;
mod update;
mod video;

use cpu::{Cpu, Stop};
use flash::{random, Flash, Phase};
use flasher::chip_copy::{identify, read_firmware, read_flash, ViaPort};

const CRC_V0105: u32 = 0x7A1B_C5FC;
const BANK_SIZE: usize = 0x4_0000;
const SPARE: usize = 0x3_0000;
const CONFIRM_REC: usize = 0x3_1000;
const SYS_INIT: u32 = 0x548C;
const CLOCK_FN: u32 = 0x51B4;
/// Delay of N × 10 µs, used by the flash routines above.
const DELAY: u32 = 0x1774;
const MARKER: usize = 0x20;

fn crc(d: &[u8], start: u32) -> u32 {
    d.iter().fold(start, |c, &x| {
        (0..8).fold(c ^ u32::from(x), |c, _| {
            c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// Fake firmware with the V0105's size and CRC32.
fn fake_old(size: usize, seed: u64) -> Vec<u8> {
    fake_old_crc(size, seed, CRC_V0105)
}

/// Fake firmware with a chosen size and CRC32.
fn fake_old_crc(size: usize, seed: u64, target: u32) -> Vec<u8> {
    let mut s = seed;
    let mut d: Vec<u8> = (0..size - 8).map(|_| random(&mut s) as u8).collect();
    d[0x18..0x1C].copy_from_slice(&(size as u32).to_le_bytes());
    d[0x20..0x24].copy_from_slice(b"KNLT");
    // 4 bytes that bring the CRC to the requested value (undoes 32 steps starting from it).
    let undo = (0..32).fold(target, |c, _| {
        if c >> 31 == 1 {
            (c ^ 0xEDB8_8320) << 1 | 1
        } else {
            c << 1
        }
    });
    let fix = crc(&d, u32::MAX) ^ undo;
    d.extend(fix.to_le_bytes());
    assert_eq!(crc(&d, u32::MAX), target);
    d.extend(target.to_le_bytes());
    d
}

/// The same image with a different CRC32: swaps the "GMK87-AB1" tag for "GMK87-AB2" (the code doesn't read it).
pub fn other_version(img: &[u8]) -> Vec<u8> {
    let mut d = img.to_vec();
    let p = d
        .windows(9)
        .position(|w| w == b"GMK87-AB1")
        .expect("image without the generic rollback tag");
    d[p + 8] = b'2';
    let n = d.len() - 4;
    let c = crc(&d[..n], u32::MAX);
    d[n..].copy_from_slice(&c.to_le_bytes());
    d
}

#[derive(Clone)]
struct Scenario {
    new_fw: Vec<u8>,
    old_fw: Vec<u8>,
    /// Position of the new image.
    new_at: usize,
    /// Bank the chip looks at first if both are active (unconfirmed: tests both).
    prefers: usize,
}

impl Scenario {
    fn old_at(&self) -> usize {
        BANK_SIZE - self.new_at
    }

    /// State right after the update: new one active, old one with its marker zeroed.
    fn just_updated(&self) -> Flash {
        let mut m = vec![0xFF; 0x10_0000];
        let mut s = 99;
        m[0x8_0000..].fill_with(|| random(&mut s) as u8); // config: must not be touched
        m[self.new_at..][..self.new_fw.len()].copy_from_slice(&self.new_fw);
        m[self.old_at()..][..self.old_fw.len()].copy_from_slice(&self.old_fw);
        m[self.old_at() + MARKER] = 0;
        let mut f = Flash::new(m);
        f.allowed = self.allowed();
        f
    }

    pub(crate) fn allowed(&self) -> Vec<std::ops::Range<usize>> {
        let (n, a) = (self.new_at, self.old_at());
        vec![
            n + SPARE..n + SPARE + 0x1000,
            n + CONFIRM_REC..n + CONFIRM_REC + 0x1000, // v8: only without an intact firmware in the other bank
            a..a + 0x1000,
            n + MARKER..n + MARKER + 1,
        ]
    }

    fn boot_bank(&self, f: &Flash) -> Option<usize> {
        [self.prefers, BANK_SIZE - self.prefers]
            .into_iter()
            .find(|&b| f.mem[b + MARKER] == 0x4B)
    }

    fn old_intact(&self, f: &Flash) -> bool {
        f.mem[self.old_at()..][..self.old_fw.len()] == self.old_fw
    }

    /// Powers the keyboard on once into the new image.
    fn power_on(
        &self,
        f: Flash,
        cut: Option<(usize, Phase, u64)>,
    ) -> Result<(Flash, bool), String> {
        let status = f.status;
        let mut f = Flash::new(f.mem);
        f.status = status;
        f.cut = cut;
        f.allowed = self.allowed();
        let mut cpu = Cpu::new(&mut f, self.new_at as u32);
        match cpu.run(CLOCK_FN, &[SYS_INIT]) {
            Ok(_) => Ok((f, false)),
            Err(Stop::PowerCut) => Ok((f, true)),
            Err(Stop::Error(e)) => Err(e),
        }
    }

    /// Returns `false` in the only undefended case: the erase of the old one's 1st sector stopped at
    /// the exact instant when the marker (which rises from 0x00 to 0xFF) was 0x4B, and the chip prefers that bank.
    /// After a cut: powering on again as many times as needed must end on the old one, intact.
    fn recover(&self, mut f: Flash) -> Result<bool, String> {
        for _ in 0..3 {
            let b = self.boot_bank(&f).ok_or("DEAD KEYBOARD: no active bank")?;
            if b == self.old_at() {
                return match (self.old_intact(&f), f.half_erased) {
                    (true, _) => Ok(true),
                    (false, Some(a)) if a == b => Ok(false),
                    _ => Err("BOOTED INTO THE CORRUPTED OLD FIRMWARE".into()),
                };
            }
            f = self.power_on(f, None)?.0;
        }
        Err("did not return to the old firmware".into())
    }
}

/// Sends a packet to the image's VIA handler, the way the 2.4G radio delivers it, and returns the response.
pub fn via(cpu: &mut Cpu, request: &[u8]) -> Result<Vec<u8>, Stop> {
    for i in 0..32 {
        cpu.write8(0x9_2244 + i as u32, request.get(i).copied().unwrap_or(0))?;
    }
    cpu.write8(0x8_0C0F, 1)?; // 2.4G mode
    cpu.write8(0x8_0DC2, 1)?; // packet received
    cpu.pc = 0x2001_B88C;
    cpu.x[1] = 0x1_FFF0;
    let before = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
    cpu.run(0x1_FFF0, &[])?;
    let after = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
    assert_eq!(before, after, "saved registers changed");
    assert_eq!(cpu.read8(0x8_0DC2)?, 2, "response not marked for sending");
    (0..32).map(|i| cpu.read8(0x9_2244 + i)).collect()
}

struct SimulatedPort<'a, 'b>(&'a mut Cpu<'b>, Option<Vec<u8>>);

impl ViaPort for SimulatedPort<'_, '_> {
    fn send(&mut self, p: &[u8; 32]) -> Result<(), String> {
        self.1 = Some(via(self.0, p).map_err(|e| format!("{e:?}"))?);
        Ok(())
    }
    fn receive(&mut self, _: std::time::Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.1.take())
    }
}

/// The image reuses the last config saved by the V0105 and ignores whatever doesn't make sense.
fn old_config(cpu: &mut Cpu) -> Result<(), Stop> {
    const CONFIG: u32 = 0x8_0520;
    const FIELDS: [usize; 18] = [
        1, 2, 3, 4, 5, 6, 7, 8, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46,
    ];
    let saved_flash = cpu.flash.mem[0x8_3000..0x8_4000].to_vec();
    let mut run = |records: &[[u8; 48]]| -> Result<Vec<u8>, Stop> {
        cpu.flash.mem[0x8_3000..0x8_4000].fill(0xFF);
        for (i, r) in records.iter().enumerate() {
            cpu.flash.mem[0x8_3000 + 48 * i..][..48].copy_from_slice(r);
        }
        for i in 0..64 {
            cpu.write8(CONFIG + i, if i == 49 { 11 } else { 0x77 })?;
        }
        cpu.pc = 0x2001_008C;
        cpu.x[1] = 0x1_FFF0;
        let before = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
        cpu.run(0x1_FFF0, &[DELAY])?;
        assert_eq!(
            before,
            (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec())
        );
        (0..64).map(|i| cpu.read8(CONFIG + i)).collect()
    };
    // Real record from the project keyboard (2026-12-16).
    let mut real = [0u8; 48];
    for (i, v) in [
        (1, 3),
        (3, 4),
        (8, 255),
        (9, 0x1D),
        (18, 3),
        (20, 255),
        (27, 255),
        (28, 2),
        (29, 9),
        (30, 2),
        (33, 1),
        (34, 8),
        (43, 0x64),
        (45, 1),
        (46, 9),
        (47, 0x1E),
    ] {
        real[i] = v;
    }
    let mut defaults = vec![0x77; 64];
    (defaults[27], defaults[49]) = (0xFF, 11);
    let mut expected = defaults.clone();
    FIELDS.iter().for_each(|&i| expected[i] = real[i]);
    let other = {
        let mut r = real;
        r[1] = 9;
        r[34] = 1;
        r
    };
    assert_eq!(run(&[real])?, expected);
    assert_eq!(
        run(&[other, other, real])?,
        expected,
        "did not use the last one"
    );
    assert_eq!(run(&[real; 85])?, expected, "full sector");
    assert_eq!(run(&[])?, defaults);
    for (i, v) in [
        (0, 1),
        (1, 19),
        (2, 10),
        (3, 200),
        (27, 1),
        (33, 3),
        (34, 0),
        (46, 0),
        (46, 83),
        (43, 59),
    ] {
        let mut bad = real;
        bad[i] = v;
        assert_eq!(run(&[bad])?, defaults, "accepted byte {i} = {v}");
    }
    cpu.flash.mem[0x8_3000..0x8_4000].copy_from_slice(&saved_flash);
    println!("V0105 config: last record used, 10 odd records ignored, F row on multimedia");
    Ok(())
}

/// Reads a region of flash through command 0x03.
fn read_via(cpu: &mut Cpu, address: u32, n: u8) -> Result<Vec<u8>, Stop> {
    let e = address.to_be_bytes();
    via(cpu, &[3, e[1], e[2], e[3], n])
}

/// Cuts power at each operation of the rollback and checks that the keyboard always ends up on the old one.
fn power_cut_tests(new_fw: &[u8], new_at: usize, prefers: usize) -> Result<(), String> {
    let mut seed = 0x1234_5678_9ABC_DEF1 ^ (new_at + prefers / 2) as u64;
    // A CRC that isn't the V0105's: since v8 the rollback accepts any intact firmware.
    let c = Scenario {
        new_fw: new_fw.to_vec(),
        old_fw: fake_old_crc(0x2_1A34, 7 + new_at as u64, 0x0BAD_C0DE),
        new_at,
        prefers,
    };
    let (f, _) = c.power_on(c.just_updated(), None)?;
    assert!(c.old_intact(&f) && f.mem[new_at + MARKER] == 0);
    // From here on, a small old firmware: the CRC dominates the runtime and the path is the same.
    let c = Scenario {
        old_fw: fake_old_crc(0x3A34, 7 + new_at as u64, 0x5EED_1234),
        ..c
    };
    // No cut.
    let (f, _) = c.power_on(c.just_updated(), None)?;
    let total = f.operations;
    assert!(c.old_intact(&f) && f.mem[new_at + MARKER] == 0);
    assert_eq!(c.boot_bank(&f), Some(c.old_at()));
    assert!(f.mem[0x8_0000..] == c.just_updated().mem[0x8_0000..]);
    // One cut at each point.
    let (mut cases, mut undefended) = (0, 0);
    for op in 0..total {
        for phase in [Phase::Before, Phase::During, Phase::After] {
            for _ in 0..if phase == Phase::During { 3 } else { 1 } {
                let s = random(&mut seed);
                let (f, was_cut) = c.power_on(c.just_updated(), Some((op, phase, s)))?;
                assert!(was_cut);
                undefended += usize::from(
                    !c.recover(f)
                        .map_err(|e| format!("{e}: operation {op}, {phase:?}"))?,
                );
                cases += 1;
            }
        }
    }
    // Several consecutive cuts, at random.
    for case in 0..100 {
        let mut f = c.just_updated();
        for _ in 0..4 {
            if c.boot_bank(&f) != Some(new_at) {
                break;
            }
            let op = random(&mut seed) as usize % total;
            let phase =
                [Phase::Before, Phase::During, Phase::After][random(&mut seed) as usize % 3];
            f = c.power_on(f, Some((op, phase, random(&mut seed))))?.0;
        }
        undefended += usize::from(
            !c.recover(f)
                .map_err(|e| format!("{e}: consecutive cuts, case {case}"))?,
        );
    }
    println!("new at {new_at:#x}, chip prefers {prefers:#x}: {total} operations, {cases} single cuts and 100 sequences; undefended (marker read as 0x4B midway through the erase): {undefended}");
    Ok(())
}

fn main() -> Result<(), String> {
    let arg = |i| {
        std::env::args()
            .nth(i)
            .ok_or("usage: simulator V0111.bin IMAGE.bin")
    };
    if arg(1)? == "--lights" {
        let new_fw = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let c = Scenario {
            old_fw: fake_old(0x3A34, 5),
            new_at: BANK_SIZE,
            new_fw,
            prefers: 0,
        };
        let mut f = c.just_updated();
        let mut cpu = Cpu::new(&mut f, BANK_SIZE as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        let n = |i| arg(i)?.parse::<u8>().map_err(|e| e.to_string());
        return lights::explore(&mut cpu, &arg(3)?, n(4)?, n(5)?, n(6)?);
    }
    if arg(1)? == "--clock" {
        let new_fw = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let system = std::fs::read(arg(3)?).map_err(|e| e.to_string())?;
        let c = Scenario {
            old_fw: fake_old(0x3A34, 5),
            new_at: BANK_SIZE,
            new_fw,
            prefers: 0,
        };
        let mut f = c.just_updated();
        let mut cpu = Cpu::new(&mut f, BANK_SIZE as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        clock::show_map(&mut cpu, &system)?;
        return clock::check_headers(&mut cpu, &system, std::env::args().any(|a| a == "--v7"));
    }
    if arg(1)? == "--side" {
        let new_fw = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let c = Scenario {
            old_fw: fake_old(0x3A34, 5),
            new_at: BANK_SIZE,
            new_fw,
            prefers: 0,
        };
        let mut f = c.just_updated();
        let mut cpu = Cpu::new(&mut f, BANK_SIZE as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        side::explore(&mut cpu)?;
        return if std::env::args().any(|a| a == "--v7") {
            side::run_tests(&mut cpu)
        } else {
            Ok(())
        };
    }
    if arg(1)? == "--images" {
        let new_fw = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let c = Scenario {
            old_fw: fake_old(0x3A34, 5),
            new_at: BANK_SIZE,
            new_fw,
            prefers: 0,
        };
        let mut f = c.just_updated();
        let mut cpu = Cpu::new(&mut f, BANK_SIZE as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        image::run_tests(&mut cpu)?;
        side::run_tests(&mut cpu)?;
        return video::run_tests(&mut cpu);
    }
    if arg(1)? == "--settings" {
        let new_fw = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        return settings::run_tests(&new_fw);
    }
    if arg(1)? == "--ab" {
        let original = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let new_fw = std::fs::read(arg(3)?).map_err(|e| e.to_string())?;
        ab::run_all(&arg(2)?, &original, &new_fw)?;
        return settings::run_tests(&new_fw);
    }
    if arg(1)? == "--update" {
        let read_arg = |i| std::fs::read(arg(i)?).map_err(|e| e.to_string());
        let (old_fw, new_fw) = (read_arg(2)?, read_arg(3)?);
        return std::thread::scope(|t| {
            [0, BANK_SIZE]
                .map(|b| {
                    t.spawn({
                        let (a, n) = (&old_fw, &new_fw);
                        move || update::run_tests(a, n, b)
                    })
                })
                .into_iter()
                .try_for_each(|h| h.join().map_err(|_| "test failed".to_string())?)
        });
    }
    let original = std::fs::read(arg(1)?).map_err(|e| e.to_string())?;
    let new_fw = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
    std::thread::scope(|t| {
        let tests: Vec<_> = [
            (0, 0),
            (0, BANK_SIZE),
            (BANK_SIZE, 0),
            (BANK_SIZE, BANK_SIZE),
        ]
        .into_iter()
        .map(|(new_at, prefers)| {
            t.spawn({
                let new_fw = &new_fw;
                move || {
                    power_cut_tests(new_fw, new_at, prefers)?;
                    confirm::run_tests(new_fw, new_at, prefers)
                }
            })
        })
        .collect();
        tests
            .into_iter()
            .try_for_each(|h| h.join().map_err(|_| "test failed".to_string())?)
    })?;

    confirm::no_old(&new_fw)?;
    ab::run_all(&arg(1)?, &original, &new_fw)?;
    settings::run_tests(&new_fw)?;
    // Flash locked, as the firmware leaves it after boot.
    for status in [[0x30, 0], [0x7C, 0x42], [0, 0x40]] {
        let c = Scenario {
            new_fw: new_fw.clone(),
            old_fw: fake_old(0x3A34, 3),
            new_at: BANK_SIZE,
            prefers: 0,
        };
        let mut f = c.just_updated();
        f.status = status;
        let (f, _) = c.power_on(f, None)?;
        assert!(
            c.old_intact(&f) && f.mem[BANK_SIZE + MARKER] == 0,
            "locked: {status:x?}"
        );
        assert_eq!(f.status, [0, status[1] & 0x3F]);
    }
    println!("flash locked: it unlocks and rolls back");

    // Copy the entire old firmware through VIA, after the rollback.
    let c = Scenario {
        old_fw: fake_old(0x2_1A34, 5),
        new_at: BANK_SIZE,
        new_fw,
        prefers: 0,
    };
    let mut f = c.just_updated();
    let mut cpu = Cpu::new(&mut f, BANK_SIZE as u32);
    let describe = |p| match p {
        Stop::PowerCut => "cut".to_string(),
        Stop::Error(e) => e,
    };
    cpu.run(CLOCK_FN, &[SYS_INIT]).map_err(describe)?;
    // After the hook, no firmware routine may change the chip's flash.
    let before = (cpu.flash.mem.clone(), cpu.flash.operations);
    for (routine, args) in [
        (0x2000_AD44, [0x8_3000, 0, 0]),         // erase sector
        (0x2000_ACE0, [0x8_3000, 64, 0x8_0520]), // write page
        (0x2000_F938, [0x8_2000, 64, 0x8_0560]), // write config
        (0x2000_FF6C, [0x40, 0x8_3000, 0x40]),   // append record
        (0x2001_008C, [0, 0, 0]),                // load config / restore defaults
    ] {
        cpu.x[10..13].copy_from_slice(&args);
        cpu.x[13] = 0x8_0520;
        cpu.x[1] = 0x1_FFF0;
        cpu.pc = routine;
        cpu.run(0x1_FFF0, &[DELAY]).map_err(describe)?;
    }
    assert!((&cpu.flash.mem, cpu.flash.operations) == (&before.0, before.1));
    println!("firmware write routines: blocked, config intact");
    // Keys after the config routine: defaults with the VIA protocol codes in use.
    let key_at = |cpu: &mut Cpu, base: u32, i: u32| -> Result<[u8; 2], Stop> {
        Ok([cpu.read8(base + 2 * i)?, cpu.read8(base + 2 * i + 1)?])
    };
    for (protocol, fn_key, light) in [
        (9, [0x51, 0x01], [0x5C, 0xCC]),
        (11, [0x52, 0x21], [0x78, 0x2A]),
    ] {
        cpu.write8(0x8_0551, protocol).map_err(describe)?;
        cpu.pc = 0x2001_008C;
        cpu.x[1] = 0x1_FFF0;
        let before = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
        cpu.run(0x1_FFF0, &[DELAY]).map_err(describe)?;
        assert_eq!(
            before,
            (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec())
        );
        let (layer0, layer1) = (0x8_0800 - 196, 0x8_0800 + 44);
        assert_eq!(
            key_at(&mut cpu, layer0, 85).map_err(describe)?,
            fn_key,
            "Fn key"
        );
        assert_eq!(
            key_at(&mut cpu, layer1, 26).map_err(describe)?,
            light,
            "light shortcut"
        );
        assert_eq!(
            key_at(&mut cpu, layer0, 0).map_err(describe)?,
            [0, 0x29],
            "Esc"
        );
    }
    assert!((&cpu.flash.mem, cpu.flash.operations) == (&before.0, before.1));
    println!("Fn key and shortcuts: correct codes in both protocols, without writing");
    old_config(&mut cpu).map_err(describe)?;
    screen::run_tests(&mut cpu).map_err(describe)?;
    image::run_tests(&mut cpu)?;
    side::run_tests(&mut cpu)?;
    video::run_tests(&mut cpu)?;
    // The real copy program, through the same handler.
    let mut port = SimulatedPort(&mut cpu, None);
    assert_eq!(identify(&mut port)?, 9);
    let (copy_img, crc) = read_firmware(&mut port, 0, |_| {})?;
    assert!(copy_img == c.old_fw && crc == CRC_V0105, "copy differs");
    assert!(read_firmware(&mut port, 0x8_0000, |_| {}).is_err());
    // The last bytes and the address's 64 KB rollover.
    for a in [0xF_F000, 0xFFF0] {
        assert!(
            read_flash(&mut port, a, 0x1000.min(0x10_0000 - a), |_| {})?
                == port.0.flash.mem[a..a + 0x1000.min(0x10_0000 - a)]
        );
    }
    for (a, n) in [(0, 0), (0, 28), (0, 255), (0xF_FFF0, 17), (0xFF_FFFF, 1)] {
        let r = read_via(&mut cpu, a, n).map_err(describe)?;
        assert_eq!(
            (r[0], r[2]),
            (1, 9),
            "invalid request accepted: {a:#x}, {n}"
        );
    }
    println!(
        "copy over VIA: {} identical bytes; invalid requests refused",
        copy_img.len()
    );
    Ok(())
}
