//! Simulates the cable update with the real `FFEF` handler of the V0111, in the format of the
//! official updater, and checks what is left in flash when something goes wrong.

use std::collections::VecDeque;
use std::time::Duration;

use flasher::{keyboard_crc, packets, send_image, Port};

use crate::cpu::{Cpu, Stop};
use crate::flash::{random, Flash, Phase};
use crate::{BANK_SIZE, CLOCK_FN, CONFIRM_REC, DELAY, MARKER, SYS_INIT};

const HANDLER_FN: u32 = 0x2001_C508;
const PACKET_BUF: u32 = 0x9_2504;
const USB_SEND_FN: u32 = 0x2001_B768;
const RADIO_OFF_FN: u32 = 0x2000_FE88;
/// End of the update: receives the result code and reboots.
const FINISH: u32 = 0x2001_C3DC;
const RETURN_ADDR: u32 = 0x1_FFF0;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The firmware finished and is about to reboot; 0 = success.
    Code(u32),
    PowerLost,
    /// The packets ran out and the keyboard is still waiting.
    Waiting,
}

/// What an update starting from `bank` is allowed to change.
fn allowed(bank: usize) -> Vec<std::ops::Range<usize>> {
    let dest = BANK_SIZE - bank;
    vec![
        dest..dest + 0x3_F000,
        bank + MARKER..bank + MARKER + 1,
        // v8 without an intact firmware in the other bank: at power-up, it only writes its own confirmation record
        bank + CONFIRM_REC..bank + CONFIRM_REC + 0x1000,
    ]
}

/// Simulated keyboard on the cable: each packet goes through the real handler of the running firmware.
struct Keyboard<'a> {
    cpu: Cpu<'a>,
    responses: VecDeque<Vec<u8>>,
    outcome: Option<Outcome>,
    /// Disappears from this packet on (cable unplugged).
    unplug_at: Option<usize>,
    received: usize,
}

impl<'a> Keyboard<'a> {
    fn power_on(f: &'a mut Flash, bank: usize) -> Result<Self, Stop> {
        let mut cpu = Cpu::new(f, bank as u32);
        cpu.run(CLOCK_FN, &[SYS_INIT])?;
        // What sys_init would do: address of the other bank (0x200154B4).
        for (i, b) in ((BANK_SIZE - bank) as u32)
            .to_le_bytes()
            .into_iter()
            .enumerate()
        {
            cpu.write8(0xAF8 + i as u32, b)?;
        }
        // CRC that main computes at power-up, for the version query.
        let size = (0..4).try_fold(0, |v, i| {
            Ok::<_, Stop>(v | u32::from(cpu.read8(0x2000_0018 + i)?) << (8 * i))
        })?;
        for i in 0..4 {
            let b = cpu.read8(0x2000_0000 + size - 4 + i)?;
            cpu.write8(0x8_0C34 + i, b)?;
        }
        cpu.write8(0x8_0C0F, 2)?; // cable mode
        cpu.loose = true;
        cpu.pc = 0x191C; // sets the flash lock, as at boot
        cpu.x[1] = RETURN_ADDR;
        cpu.run(RETURN_ADDR, &[SYS_INIT, DELAY])?;
        Ok(Keyboard {
            cpu,
            responses: VecDeque::new(),
            outcome: None,
            unplug_at: None,
            received: 0,
        })
    }

    fn handle_packet(&mut self, p: &[u8; 64]) -> Result<(), Stop> {
        let cpu = &mut self.cpu;
        for (i, &b) in p.iter().enumerate() {
            cpu.write8(PACKET_BUF + i as u32, b)?;
        }
        cpu.x[10] = 1; // data available
        cpu.x[12] = 64;
        cpu.x[1] = RETURN_ADDR;
        cpu.pc = HANDLER_FN;
        loop {
            match cpu.run_until(&[RETURN_ADDR, FINISH, USB_SEND_FN], &[DELAY, RADIO_OFF_FN])? {
                USB_SEND_FN => {
                    assert_eq!((cpu.x[10], cpu.x[12]), (2, 64));
                    let src = cpu.x[11];
                    let r = (0..64)
                        .map(|i| cpu.read8(src + i))
                        .collect::<Result<_, _>>()?;
                    self.responses.push_back(r);
                    cpu.x[10] = 0; // sent (1 would mean "busy")
                    cpu.pc = cpu.x[1];
                }
                FINISH => {
                    let c = cpu.x[10];
                    self.responses.push_back(vec![5, 2, 3, 0, 6, 0xFF, c as u8]);
                    self.outcome = Some(Outcome::Code(c));
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
    }
}

impl Port for Keyboard<'_> {
    fn send(&mut self, p: &[u8; 64]) -> Result<(), String> {
        if self.outcome.is_some() {
            return Err("keyboard disconnected".into());
        }
        let n = self.received;
        self.received += 1;
        if self.unplug_at.is_some_and(|s| n >= s) {
            return Ok(());
        }
        match self.handle_packet(p) {
            Err(Stop::PowerCut) => {
                self.outcome = Some(Outcome::PowerLost);
                Ok(())
            }
            Err(Stop::Error(e)) => panic!("{e}"),
            Ok(()) => Ok(()),
        }
    }

    fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.responses.pop_front())
    }
}

/// Boots the firmware in `bank` and sends the packets without looking at the responses.
pub fn update(f: &mut Flash, bank: usize, packets: &[[u8; 64]]) -> Result<Outcome, String> {
    let mut t = match Keyboard::power_on(f, bank) {
        Ok(t) => t,
        Err(Stop::PowerCut) => return Ok(Outcome::PowerLost),
        Err(Stop::Error(e)) => return Err(e),
    };
    for p in packets {
        t.send(p)?;
        if let Some(f) = t.outcome.take() {
            return Ok(f);
        }
    }
    Ok(Outcome::Waiting)
}

/// The real upload program (`flasher`) run against the simulated firmware.
fn test_flasher(
    fresh_flash: impl Fn() -> Flash,
    bank: usize,
    old_fw: &[u8],
    new_fw: &[u8],
) -> Result<(), String> {
    let describe = |p| format!("{p:?}");
    let dest = BANK_SIZE - bank;
    let total = packets(new_fw).len();

    let mut f = fresh_flash();
    let mut t = Keyboard::power_on(&mut f, bank).map_err(describe)?;
    let crc = u32::from_le_bytes(old_fw[old_fw.len() - 4..].try_into().unwrap());
    assert_eq!(keyboard_crc(&mut t)?, crc);
    let mut seen = 0;
    send_image(&mut t, new_fw, |_, _| seen += 1)?;
    assert_eq!(seen, total - 1);
    assert!(t.responses.is_empty(), "a response was left over");
    assert!(f.mem[dest..][..new_fw.len()] == *new_fw && f.mem[bank + MARKER] == 0);

    // Cable unplugged: the program stops at the first silence and sends nothing more.
    for s in [0, 1, 500, total - 1] {
        let mut f = fresh_flash();
        let mut t = Keyboard::power_on(&mut f, bank).map_err(describe)?;
        t.unplug_at = Some(s);
        let e = send_image(&mut t, new_fw, |_, _| {}).unwrap_err();
        assert!(e.contains("stopped responding"), "{e}");
        assert_eq!(t.received, s + 1);
        assert!(f.mem[bank..][..old_fw.len()] == *old_fw && f.mem[dest + MARKER] != 0x4B);
    }
    // Power loss midway: also stops, and the old one stays.
    let mut f = fresh_flash();
    f.cut = Some((5000, Phase::During, 1));
    let mut t = Keyboard::power_on(&mut f, bank).map_err(describe)?;
    send_image(&mut t, new_fw, |_, _| {}).unwrap_err();
    assert!(f.mem[bank..][..old_fw.len()] == *old_fw && f.mem[dest + MARKER] != 0x4B);
    // Corrupted image: it doesn't even start.
    let mut bad = new_fw.to_vec();
    bad[0x5000] ^= 1;
    let mut f = fresh_flash();
    let mut t = Keyboard::power_on(&mut f, bank).map_err(describe)?;
    assert!(send_image(&mut t, &bad, |_, _| {})
        .unwrap_err()
        .contains("CRC32"));
    assert_eq!(t.received, 0);
    println!(
        "from {bank:#x}: flasher sends correctly ({total} packets) and stops at the first failure"
    );
    Ok(())
}

/// `new_fw` must have been built with `--old-crc` equal to the CRC of `old_fw`.
pub fn run_tests(old_fw: &[u8], new_fw: &[u8], bank: usize) -> Result<(), String> {
    let dest = BANK_SIZE - bank;
    let fresh_flash = || {
        let mut m = vec![0xFF; 0x10_0000];
        m[bank..][..old_fw.len()].copy_from_slice(old_fw);
        let mut f = Flash::new(m);
        f.allowed = allowed(bank);
        f
    };
    let good_packets = packets(new_fw);
    test_flasher(fresh_flash, bank, old_fw, new_fw)?;

    // Normal path, and then the rollback.
    let mut f = fresh_flash();
    assert_eq!(update(&mut f, bank, &good_packets)?, Outcome::Code(0));
    assert!(f.mem[dest..][..new_fw.len()] == *new_fw);
    let mut expected = old_fw.to_vec();
    expected[MARKER] = 0;
    assert!(
        f.mem[bank..][..old_fw.len()] == expected,
        "old firmware changed"
    );
    let total = f.operations;
    let c = crate::Scenario {
        new_fw: new_fw.to_vec(),
        old_fw: old_fw.to_vec(),
        new_at: dest,
        prefers: 0,
    };
    let (f, _) = c.power_on(f, None)?;
    assert!(f.mem[bank..][..old_fw.len()] == *old_fw && f.mem[dest + MARKER] == 0);

    // During the trial (rollback already set up), another update must not touch the old one.
    let mut f = c.just_updated();
    // The returned code is meaningless: without writing anything, the firmware checks the old one,
    // which is valid, and answers 0. Whoever updates must query the version afterwards.
    update(&mut f, dest, &good_packets)?;
    assert!(
        c.old_intact(&f),
        "an update during the trial touched the old firmware"
    );
    assert_eq!(c.boot_bank(&f), Some(bank));

    // No rollback possible (the other bank doesn't hold the old one), the image still accepts another firmware.
    let mut m = vec![0xFF; 0x10_0000];
    m[dest..][..new_fw.len()].copy_from_slice(new_fw);
    let mut f = Flash::new(m);
    f.allowed = allowed(dest);
    assert_eq!(update(&mut f, dest, &packets(old_fw))?, Outcome::Code(0));
    assert!(f.mem[bank..][..old_fw.len()] == *old_fw && f.mem[dest + MARKER] == 0);
    println!("from {bank:#x}: during the trial the old firmware stays protected; with no way back, it accepts another firmware");

    // Faulty file or transmission: the old one must stay active and the new one must not.
    let mut s = 77 + bank as u64;
    let mut bad_cases: Vec<(String, Vec<[u8; 64]>)> = Vec::new();
    for pos in [0x40, 0x1_0000, new_fw.len() - 2] {
        let mut img = new_fw.to_vec();
        img[pos] ^= 1;
        bad_cases.push((
            format!("flipped bit in the file at {pos:#x}"),
            packets(&img),
        ));
    }
    for _ in 0..4 {
        let i = 1 + random(&mut s) as usize % (good_packets.len() - 2);
        let mut p = good_packets.clone();
        p[i][10] ^= 0x10;
        bad_cases.push((format!("packet {i} altered"), p));
        let mut p = good_packets.clone();
        p.remove(i);
        bad_cases.push((format!("packet {i} lost"), p));
        bad_cases.push((
            format!("cable unplugged at packet {i}"),
            good_packets[..i].to_vec(),
        ));
    }
    let n = bad_cases.len();
    for (name, p) in bad_cases {
        let mut f = fresh_flash();
        let outcome = update(&mut f, bank, &p)?;
        assert_ne!(outcome, Outcome::Code(0), "accepted: {name}");
        assert!(
            f.mem[bank..][..old_fw.len()] == *old_fw,
            "damaged the old firmware: {name}"
        );
        assert_ne!(
            f.mem[dest + MARKER],
            0x4B,
            "activated the new firmware: {name}"
        );
    }

    // Power loss: start, end (all operations) and random points.
    let points: Vec<usize> = (0..6)
        .chain((0..40).map(|_| random(&mut s) as usize % total))
        .chain(total - 6..total)
        .collect();
    let mut cuts = 0;
    for &op in &points {
        for phase in [Phase::Before, Phase::During, Phase::After] {
            let mut f = fresh_flash();
            f.cut = Some((op, phase, random(&mut s)));
            assert_eq!(update(&mut f, bank, &good_packets)?, Outcome::PowerLost);
            let old_ok = f.mem[bank..][..old_fw.len()] == *old_fw;
            let new_ok = f.mem[dest..][..new_fw.len()] == *new_fw;
            let marker_set = |b: usize| f.mem[b + MARKER] == 0x4B;
            assert!(
                marker_set(bank) || marker_set(dest),
                "DEAD: operation {op} {phase:?}"
            );
            assert!(!marker_set(bank) || old_ok, "operation {op} {phase:?}");
            assert!(!marker_set(dest) || new_ok, "operation {op} {phase:?}");
            cuts += 1;
        }
    }
    println!("update from {bank:#x}: {total} operations; rollback correct; {n} bad transmissions refused; {cuts} cuts without losing the keyboard");
    Ok(())
}
