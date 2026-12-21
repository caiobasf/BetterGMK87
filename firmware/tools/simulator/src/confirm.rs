//! Commands `04 02` (confirm) and `04 03` (roll back): at any power cut, the bank the chip
//! picks must hold a complete firmware, and the old one must be able to come back.

use crate::cpu::{Cpu, Stop};
use crate::flash::{random, Flash, Phase};
use crate::{fake_old, via, Scenario, BANK_SIZE, CLOCK_FN, MARKER, SYS_INIT};

pub(crate) const CONFIRM: [u8; 5] = [4, 2, b'S', b'I', b'M'];
pub(crate) const ROLLBACK: [u8; 5] = [4, 3, b'V', b'O', b'L'];

impl Scenario {
    /// Boots the new image, sends the request (with an optional cut) and returns the flash and the response.
    pub(crate) fn request(
        &self,
        f: Flash,
        request: &[u8],
        cut: Option<(usize, Phase, u64)>,
    ) -> Result<(Flash, Option<u8>), String> {
        let (mem, status) = (f.mem, f.status);
        let mut f = Flash::new(mem);
        f.status = status;
        let (n, a) = (self.new_at, self.old_at());
        f.allowed = vec![n..n + 0x1000, n + 0x3_0000..n + 0x3_2000, a..a + 0x1000];
        let mut cpu = Cpu::new(&mut f, n as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        cpu.flash.operations = 0;
        cpu.flash.cut = cut;
        match via(&mut cpu, request) {
            Ok(r) => {
                assert_eq!(r[..2], request[..2]);
                Ok((f, Some(r[2])))
            }
            Err(Stop::PowerCut) => Ok((f, None)),
            Err(Stop::Error(e)) => Err(e),
        }
    }

    pub(crate) fn new_intact(&self, f: &Flash) -> bool {
        let m = &f.mem[self.new_at..][..self.new_fw.len()];
        m[..MARKER] == self.new_fw[..MARKER] && m[MARKER + 1..] == self.new_fw[MARKER + 1..]
    }

    /// Where the chip would boot, with the guarantee that a complete firmware is there.
    pub(crate) fn boot_intact(&self, f: &Flash) -> Result<usize, String> {
        let b = self.boot_bank(f).ok_or("DEAD: no active bank")?;
        let ok = if b == self.new_at {
            self.new_intact(f)
        } else {
            self.old_intact(f)
        };
        // The only undefended case, same as the automatic rollback: marker read as 0x4B in the middle of the erase.
        if ok || f.half_erased == Some(b) {
            Ok(b)
        } else {
            Err(format!("bank {b:#x} active and incomplete"))
        }
    }

    /// From any state in which the new one boots, requesting the rollback must yield the old one, intact.
    fn rollback_from(&self, f: Flash) -> Result<(), String> {
        let (f, r) = self.request(f, &ROLLBACK, None)?;
        if r != Some(0) || !self.old_intact(&f) || f.mem[self.new_at + MARKER] == 0x4B {
            return Err(format!("the requested rollback failed: {r:?}"));
        }
        Ok(())
    }
}

pub fn run_tests(new_fw: &[u8], new_at: usize, prefers: usize) -> Result<(), String> {
    let c = Scenario {
        new_fw: new_fw.to_vec(),
        old_fw: fake_old(0x3A34, 11),
        new_at,
        prefers,
    };
    let mut s = 0xBEEF ^ (new_at + prefers / 2) as u64;

    // A wrong keyword does nothing.
    for bad in [
        [4, 2, b'V', b'O', b'L'],
        [4, 3, b'S', b'I', b'M'],
        [4, 2, 0, 0, 0],
    ] {
        let (f, r) = c.request(c.just_updated(), &bad, None)?;
        assert_eq!((r, f.operations), (Some(1), 0));
    }
    // Confirm, reboot three times, roll back.
    let (mut f, r) = c.request(c.just_updated(), &CONFIRM, None)?;
    assert_eq!(r, Some(0));
    let ops_confirm = f.operations;
    let mut kept = c.old_fw.clone();
    kept[MARKER] = 0;
    for _ in 0..3 {
        assert_eq!(c.boot_intact(&f)?, new_at);
        assert!(
            f.mem[c.old_at()..][..kept.len()] == kept,
            "old firmware not preserved"
        );
        f = c.power_on(f, None)?.0;
        assert_eq!(f.operations, 0, "wrote on power-up after being confirmed");
    }
    let confirmed_start = || Ok::<_, String>(c.request(c.just_updated(), &CONFIRM, None)?.0);
    let (f, r) = c.request(f, &ROLLBACK, None)?;
    assert_eq!(r, Some(0));
    let ops_rollback = f.operations;
    assert!(c.old_intact(&f) && c.boot_intact(&f)? == c.old_at());

    // Cuts at every operation of both commands.
    let mut cuts = 0;
    for (request, total) in [(&CONFIRM, ops_confirm), (&ROLLBACK, ops_rollback)] {
        for op in 0..total {
            for phase in [Phase::Before, Phase::During, Phase::During, Phase::After] {
                let start_flash = if request == &CONFIRM {
                    c.just_updated()
                } else {
                    confirmed_start()?
                };
                let (f, r) = c.request(start_flash, request, Some((op, phase, random(&mut s))))?;
                assert_eq!(r, None);
                let ctx = |e| format!("{request:?} operation {op} {phase:?}: {e}");
                if c.boot_intact(&f).map_err(ctx)? == new_at {
                    // The new one boots: either confirmed, or still on trial (and then it rolls back on its own).
                    let (f, _) = c.power_on(f, None).map_err(ctx)?;
                    if c.boot_intact(&f).map_err(ctx)? == new_at {
                        c.rollback_from(f).map_err(ctx)?;
                    }
                }
                cuts += 1;
            }
        }
    }
    println!("confirm/roll back, new at {new_at:#x}, chip prefers {prefers:#x}: {ops_confirm}+{ops_rollback} operations, {cuts} cuts; always an intact firmware, and the rollback works");
    Ok(())
}

/// v8: without an intact firmware in the other bank, the image never deactivates itself. At
/// power-up it just considers itself confirmed (writes its own CRC to the confirmation record);
/// confirm does the same; roll back is refused.
pub fn no_old(new_fw: &[u8]) -> Result<(), String> {
    let mut broken = fake_old(0x3A34, 13);
    broken[0x2345] ^= 4;
    let mut s = 0xC0FFEE;
    let mut garbage = vec![0u8; 0x3A34];
    garbage.iter_mut().for_each(|b| *b = random(&mut s) as u8);
    garbage[0x18..0x1C].copy_from_slice(&0x3A34u32.to_le_bytes());
    let mut cases = 0;
    for (name, other) in [
        ("erased", vec![0xFF; 0x3A34]),
        ("one flipped bit", broken),
        ("garbage with the right size", garbage),
    ] {
        for new_at in [0, BANK_SIZE] {
            let c = Scenario {
                new_fw: new_fw.to_vec(),
                old_fw: other.clone(),
                new_at,
                prefers: new_at,
            };
            let a = c.old_at();
            let start_flash = c.just_updated();
            let other_before = start_flash.mem[a..a + 0x4_0000].to_vec();
            let (f, _) = c.power_on(c.just_updated(), None)?;
            assert_eq!(
                f.mem[new_at + MARKER],
                0x4B,
                "{name}: deactivated with nowhere to roll back to"
            );
            assert!(
                f.mem[a..a + 0x4_0000] == other_before[..],
                "{name}: touched the other bank"
            );
            assert_eq!(f.operations, 2, "{name}: only the confirmation record");
            let total = f.operations;
            let (f, _) = c.power_on(f, None)?;
            assert_eq!(f.operations, 0, "{name}: wrote again on rebooting");
            assert_eq!(c.boot_bank(&f), Some(new_at));
            // Cuts in the confirmation record: the image stays active and confirms itself later.
            for op in 0..total {
                for phase in [Phase::Before, Phase::During, Phase::After] {
                    let (f, was_cut) =
                        c.power_on(c.just_updated(), Some((op, phase, random(&mut s))))?;
                    assert!(was_cut && f.mem[new_at + MARKER] == 0x4B);
                    let (f, _) = c.power_on(f, None)?;
                    let (f, _) = c.power_on(f, None)?;
                    assert_eq!((f.operations, c.boot_bank(&f)), (0, Some(new_at)));
                    cases += 1;
                }
            }
            // Confirm: succeeds and doesn't touch the other bank; roll back: refused.
            let (f, r) = c.request(c.just_updated(), &CONFIRM, None)?;
            assert_eq!(r, Some(0), "{name}: confirm");
            assert!(f.mem[a..a + 0x4_0000] == other_before[..] && f.mem[new_at + MARKER] == 0x4B);
            let (f, r) = c.request(c.just_updated(), &ROLLBACK, None)?;
            assert_eq!(r, Some(1), "{name}: roll back with nowhere to go");
            assert!(f.mem[a..a + 0x4_0000] == other_before[..] && f.mem[new_at + MARKER] == 0x4B);
        }
    }
    println!("no intact firmware in the other bank (erased, 1 flipped bit, garbage), in both banks: it never deactivates, it only treats itself as confirmed; {cases} cuts; confirm accepted, roll back refused");
    Ok(())
}
