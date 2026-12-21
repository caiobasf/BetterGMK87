//! v8: generic rollback with the real firmwares in the other bank, A/B update (the project image
//! flashes the next one through `FFEF`, without going through the V0105) and flashing a factory
//! firmware.

use flasher::packets;

use crate::confirm::{CONFIRM, ROLLBACK};
use crate::cpu::Cpu;
use crate::flash::{random, Flash, Phase};
use crate::update::{update, Outcome};
use crate::{other_version, via, Scenario, BANK_SIZE, CLOCK_FN, CONFIRM_REC, MARKER, SYS_INIT};

fn read_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// CRC32 stored at the end of the image.
fn crc_of(img: &[u8]) -> [u8; 4] {
    img[img.len() - 4..].try_into().unwrap()
}

/// Rollback, confirm and roll back with each real firmware in the other bank, in both banks.
fn real_firmwares(new_fw: &[u8], olds: &[(&str, Vec<u8>)]) -> Result<(), String> {
    for (name, old_fw) in olds {
        for new_at in [0, BANK_SIZE] {
            let c = Scenario {
                new_fw: new_fw.to_vec(),
                old_fw: old_fw.clone(),
                new_at,
                prefers: new_at,
            };
            let ctx = |e: String| format!("{name}, new at {new_at:#x}: {e}");
            // On booting the new one: the old one becomes active again, intact; the new one deactivates.
            let (f, _) = c.power_on(c.just_updated(), None).map_err(ctx)?;
            assert!(c.old_intact(&f), "{name}: old firmware did not stay intact");
            assert_eq!(
                f.mem[new_at + MARKER],
                0,
                "{name}: new firmware stayed active"
            );
            assert_eq!(c.boot_bank(&f), Some(c.old_at()));
            // Confirm: the new one stays, the old one is kept (only its marker zeroed).
            let (f, r) = c.request(c.just_updated(), &CONFIRM, None).map_err(ctx)?;
            assert_eq!(r, Some(0), "{name}: confirm");
            assert_eq!(c.boot_intact(&f).map_err(ctx)?, new_at);
            let mut kept = old_fw.clone();
            kept[MARKER] = 0;
            assert!(f.mem[c.old_at()..][..old_fw.len()] == kept[..]);
            let (f, _) = c.power_on(f, None).map_err(ctx)?;
            assert_eq!(
                f.operations, 0,
                "{name}: wrote on rebooting while confirmed"
            );
            // Roll back: the old one, intact, becomes active again.
            let (f, r) = c.request(f, &ROLLBACK, None).map_err(ctx)?;
            assert_eq!(r, Some(0), "{name}: roll back");
            assert!(c.old_intact(&f) && c.boot_bank(&f) == Some(c.old_at()));
        }
    }
    let names: Vec<_> = olds.iter().map(|(n, _)| *n).collect();
    println!(
        "generic rollback with real firmwares in the other bank ({}), in both banks: rollback, confirm and roll back all correct",
        names.join(", ")
    );
    Ok(())
}

/// Boots the scenario image and sends a VIA request; returns the flash and the full response.
fn ask(c: &Scenario, f: Flash, q: &[u8]) -> Result<(Flash, Vec<u8>), String> {
    let mut f = Flash::new(f.mem);
    f.allowed = c.allowed();
    let r = {
        let mut cpu = Cpu::new(&mut f, c.new_at as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        let ops = cpu.flash.operations;
        let r = via(&mut cpu, q).map_err(|e| format!("{e:?}"))?;
        assert_eq!(cpu.flash.operations, ops, "04 27 wrote");
        r
    };
    Ok((f, r))
}

/// `04 27`: state, bank, CRC of this one and of the other.
type BankState = (Flash, u8, u8, [u8; 4], [u8; 4]);

fn query_state(c: &Scenario, f: Flash) -> Result<BankState, String> {
    let (f, r) = ask(c, f, &[4, 0x27])?;
    assert_eq!((r[0], r[1], r[4]), (4, 0x27, 0));
    Ok((
        f,
        r[5],
        r[6],
        r[7..11].try_into().unwrap(),
        r[11..15].try_into().unwrap(),
    ))
}

/// State with `a` active and confirmed in `x`, and `old` kept (zero marker) in the other bank.
fn installed(a: &[u8], old: &[u8], x: usize) -> Flash {
    let y = BANK_SIZE - x;
    let mut m = vec![0xFF; 0x10_0000];
    let mut s = 4242;
    m[0x8_0000..].fill_with(|| random(&mut s) as u8);
    m[x..][..a.len()].copy_from_slice(a);
    m[x + CONFIRM_REC..][..4].copy_from_slice(&crc_of(a));
    m[y..][..old.len()].copy_from_slice(old);
    m[y + MARKER] = 0;
    let mut f = Flash::new(m);
    // Updating writes only to the other bank and to this one's marker; the new one's rollback, in this one's 1st sector.
    f.allowed = vec![y..y + 0x4_0000, x..x + 0x1000];
    f
}

/// Boots the image in `bank` (with no request at all) and returns the flash.
fn boot_in(f: Flash, img: &[u8], other: &[u8], bank: usize) -> Result<Flash, String> {
    let c = Scenario {
        new_fw: img.to_vec(),
        old_fw: other.to_vec(),
        new_at: bank,
        prefers: bank,
    };
    Ok(c.power_on(f, None)?.0)
}

/// After a power cut: boots as many times as needed, always from the active bank, and returns where
/// it ended up. At any moment, the active bank must hold a complete firmware.
fn resolve(
    mut f: Flash,
    a: &[u8],
    b: &[u8],
    x: usize,
    prefers: usize,
) -> Result<(usize, Flash), String> {
    let y = BANK_SIZE - x;
    for _ in 0..4 {
        let active = |b: usize| f.mem[b + MARKER] == 0x4B;
        let bank = [prefers, BANK_SIZE - prefers]
            .into_iter()
            .find(|&b| active(b))
            .ok_or("DEAD: no active bank")?;
        let (img, other) = if bank == x { (a, b) } else { (b, a) };
        let intact = {
            let m = &f.mem[bank..][..img.len()];
            m[..MARKER] == img[..MARKER] && m[MARKER + 1..] == img[MARKER + 1..]
        };
        if !intact {
            return Err(format!("bank {bank:#x} active and incomplete"));
        }
        let confirmed = f.mem[bank + CONFIRM_REC..][..4] == crc_of(img);
        if bank == x || confirmed {
            return Ok((bank, f));
        }
        // The new one, still on trial: boots and hands the place back to the old one.
        f = boot_in(f, img, other, y)?;
    }
    Err("did not settle on a firmware".into())
}

/// A (confirmed in `x`) flashes B through `FFEF`; B boots, hands the place back to A; confirm and roll back.
fn ab_update(a: &[u8], b: &[u8], old: &[u8], x: usize) -> Result<(), String> {
    let y = BANK_SIZE - x;
    let pb = packets(b);
    let mut s = 0xAB ^ x as u64;

    // Normal path.
    let mut f = installed(a, old, x);
    assert_eq!(update(&mut f, x, &pb)?, Outcome::Code(0));
    assert!(f.mem[y..][..b.len()] == *b, "B was not written in full");
    let mut a_kept = a.to_vec();
    a_kept[MARKER] = 0;
    assert!(
        f.mem[x..][..a.len()] == a_kept[..],
        "A changed beyond the marker"
    );
    let updated = f.mem.clone();
    let fresh = || {
        let mut f = Flash::new(updated.clone());
        f.allowed = vec![y..y + 0x4_0000, x..x + 0x1000];
        f
    };
    let cb = Scenario {
        new_fw: b.to_vec(),
        old_fw: a.to_vec(),
        new_at: y,
        prefers: y,
    };
    // 04 27 in each phase: B on trial (deactivated, A active and intact), B confirmed, and A.
    let (crc_a, crc_b) = (crc_of(a), crc_of(b));
    let bank_y = (y >> 16) as u8;
    let (f, e, bn, c1, c2) = query_state(&cb, fresh())?;
    assert_eq!(
        (e, bn, c1, c2),
        (0b1100, bank_y, crc_b, crc_a),
        "04 27 with B on trial"
    );
    let (f, _) = cb.request(f, &CONFIRM, None)?;
    let (_, e, _, _, c2) = query_state(&cb, f)?;
    assert_eq!((e, c2), (0b0111, crc_a), "04 27 with B confirmed");
    let ca = Scenario {
        new_fw: a.to_vec(),
        old_fw: b.to_vec(),
        new_at: x,
        prefers: x,
    };
    let (_, e, bn, c1, c2) = query_state(&ca, installed(a, &vec![0xFF; 0x3000], x))?;
    assert_eq!(
        (e, bn, c1, c2),
        (0b0011, (x >> 16) as u8, crc_a, [0; 4]),
        "04 27 with nothing in the other bank"
    );
    // B boots on trial and hands the place back to A; rebooting gives A, which writes nothing.
    let f = boot_in(fresh(), b, a, y)?;
    assert!(cb.old_intact(&f) && f.mem[y + MARKER] == 0);
    let f = boot_in(f, a, b, x)?;
    assert_eq!(f.operations, 0, "A wrote on power-up");
    assert!(cb.old_intact(&f));
    // B on trial does not accept another update (it would erase A, the only way back).
    let mut f = boot_in(fresh(), b, a, y)?;
    f.allowed = vec![y..y + 0x4_0000, x..x + 0x1000];
    update(&mut f, y, &packets(old))?;
    assert!(cb.old_intact(&f) && cb.boot_bank(&f) == Some(x));
    // Confirm B: B stays; A is kept; rebooting B writes nothing.
    let (f, r) = cb.request(fresh(), &CONFIRM, None)?;
    assert_eq!(r, Some(0));
    assert_eq!(cb.boot_intact(&f)?, y);
    assert!(f.mem[x..][..a.len()] == a_kept[..]);
    let f = boot_in(f, b, a, y)?;
    assert_eq!(f.operations, 0, "B wrote on power-up after being confirmed");
    // Roll back from confirmed B: A again, which was already confirmed and writes nothing.
    let (f, r) = cb.request(f, &ROLLBACK, None)?;
    assert_eq!(r, Some(0));
    assert!(cb.old_intact(&f) && cb.boot_bank(&f) == Some(x));
    let f = boot_in(f, a, b, x)?;
    assert_eq!(f.operations, 0);

    // Power cuts during the update: start, end and random points; both banks as preferred.
    let mut total = installed(a, old, x);
    update(&mut total, x, &pb)?;
    let total = total.operations;
    let points: Vec<usize> = (0..4)
        .chain((0..30).map(|_| random(&mut s) as usize % total))
        .chain(total - 4..total)
        .collect();
    let mut cuts = 0;
    for &op in &points {
        for phase in [Phase::Before, Phase::During, Phase::After] {
            for prefers in [x, y] {
                let mut f = installed(a, old, x);
                f.cut = Some((op, phase, random(&mut s)));
                assert_eq!(update(&mut f, x, &pb)?, Outcome::PowerLost);
                let (bank, f) = resolve(f, a, b, x, prefers)
                    .map_err(|e| format!("update, operation {op} {phase:?}: {e}"))?;
                assert_eq!(bank, x, "operation {op} {phase:?}: did not end on A");
                assert!(f.mem[x..][..a.len()] == *a, "A did not stay intact");
                cuts += 1;
            }
        }
    }
    // Cuts while B boots for the 1st time (the rollback to A).
    let ops_rollback = boot_in(fresh(), b, a, y)?.operations;
    let (mut rollback_cuts, mut undefended) = (0, 0);
    for op in 0..ops_rollback {
        for phase in [Phase::Before, Phase::During, Phase::After] {
            for prefers in [x, y] {
                let c = Scenario {
                    prefers,
                    ..cb.clone()
                };
                let (f, was_cut) = c.power_on(fresh(), Some((op, phase, random(&mut s))))?;
                assert!(was_cut);
                let mid = f.half_erased;
                let (bank, f) = match resolve(f, a, b, x, prefers) {
                    Ok(v) => v,
                    // The usual undefended case: A's marker read 0x4B in the middle of the erase.
                    Err(e) if e.contains("incomplete") && mid == Some(x) => {
                        undefended += 1;
                        rollback_cuts += 1;
                        continue;
                    }
                    Err(e) => return Err(format!("rollback, operation {op} {phase:?}: {e}")),
                };
                assert_eq!(bank, x);
                assert!(f.mem[x..][..a.len()] == *a);
                rollback_cuts += 1;
            }
        }
    }
    // Cuts while confirming B: always a complete firmware active; and A or B confirmed at the end.
    let ops_confirm = cb.request(fresh(), &CONFIRM, None)?.0.operations;
    let mut confirm_cuts = 0;
    for op in 0..ops_confirm {
        for phase in [Phase::Before, Phase::During, Phase::After] {
            for prefers in [x, y] {
                let c = Scenario {
                    prefers,
                    ..cb.clone()
                };
                let (f, r) = c.request(fresh(), &CONFIRM, Some((op, phase, random(&mut s))))?;
                assert_eq!(r, None);
                let ctx = |e| format!("confirm, operation {op} {phase:?}: {e}");
                let bank = c.boot_intact(&f).map_err(ctx)?;
                if bank == y {
                    // B booted: confirmed (stays) or still on trial (returns to A on its own).
                    let (end, _) = resolve(f, a, b, x, prefers).map_err(ctx)?;
                    assert!(end == x || end == y);
                }
                confirm_cuts += 1;
            }
        }
    }
    println!(
        "A/B from {x:#x}: v8 flashes another v8 over FFEF ({total} operations), the new one rolls back to the previous one until confirmed; on trial it refuses to update; {cuts} cuts during the flash, {rollback_cuts} during the rollback ({undefended} undefended), {confirm_cuts} while confirming; never without an intact firmware"
    );
    Ok(())
}

/// From a confirmed v8, flash a factory firmware (or a project version older than v8).
fn back_to_factory(a: &[u8], b: &[u8], other: &[(&str, Vec<u8>)], x: usize) -> Result<(), String> {
    let y = BANK_SIZE - x;
    for (name, img) in other {
        let mut f = installed(a, b, x);
        assert_eq!(
            update(&mut f, x, &packets(img))?,
            Outcome::Code(0),
            "{name}"
        );
        assert!(
            f.mem[y..][..img.len()] == img[..],
            "{name}: not written in full"
        );
        assert_eq!(
            (f.mem[y + MARKER], f.mem[x + MARKER]),
            (0x4B, 0),
            "{name}: markers"
        );
    }
    println!("from v8 at {x:#x}: V0105, V0111 and v7 flashed over FFEF and active; v8 stays stored (zero marker)");
    Ok(())
}

/// The v7 flashed from v8: its rollback only knows the V0105, so it writes nothing (no way back).
fn v7_after_v8(a: &[u8], v7: &[u8]) -> Result<(), String> {
    let c = Scenario {
        new_fw: v7.to_vec(),
        old_fw: a.to_vec(),
        new_at: BANK_SIZE,
        prefers: BANK_SIZE,
    };
    let (f, _) = c.power_on(c.just_updated(), None)?;
    assert_eq!((f.operations, f.mem[BANK_SIZE + MARKER]), (0, 0x4B));
    println!("v7 over v8: stays active and does not roll back by itself (it only knows the V0105)");
    Ok(())
}

pub fn run_all(v0111_path: &str, v0111: &[u8], new_fw: &[u8]) -> Result<(), String> {
    let official = std::path::Path::new(v0111_path)
        .parent()
        .and_then(|p| p.parent())
        .ok_or("V0111 path")?;
    let v0105 = read_file(&official.join("v0105/gmk87_v0105.bin"))?;
    let v7 = read_file(&official.join("../project/gmk87_project_v7_47C153FA.bin"))?;
    let b = other_version(new_fw);
    real_firmwares(
        new_fw,
        &[
            ("V0105", v0105.clone()),
            ("V0111", v0111.to_vec()),
            ("v7", v7.clone()),
            ("v8", b.clone()),
        ],
    )?;
    std::thread::scope(|t| {
        let h: Vec<_> = [0, BANK_SIZE]
            .map(|x| {
                let (n, b, v) = (new_fw, &b, &v0105);
                t.spawn(move || ab_update(n, b, v, x))
            })
            .into_iter()
            .collect();
        h.into_iter()
            .try_for_each(|h| h.join().map_err(|_| "test failed".to_string())?)
    })?;
    for x in [0, BANK_SIZE] {
        back_to_factory(
            new_fw,
            &b,
            &[
                ("V0105", v0105.clone()),
                ("V0111", v0111.to_vec()),
                ("v7", v7.clone()),
            ],
            x,
        )?;
    }
    v7_after_v8(new_fw, &v7)
}
