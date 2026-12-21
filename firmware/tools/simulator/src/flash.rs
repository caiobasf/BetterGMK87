//! NOR flash memory behind the chip's registers: programming only takes bits from 1 to 0, erasing
//! sets 4 KB to 0xFF, and power can be lost before, during or after each operation.

pub struct PowerCut;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Before,
    During,
    After,
}

pub struct Flash {
    pub mem: Vec<u8>,
    /// (operation number, phase, corruption seed)
    pub cut: Option<(usize, Phase, u64)>,
    pub operations: usize,
    /// Ranges where erasing or writing is allowed; anything else is a fatal error.
    pub allowed: Vec<std::ops::Range<usize>>,
    /// Sector whose erase was interrupted.
    pub half_erased: Option<usize>,
    /// Status registers 1 and 2. With BP or CMP set, the lower 512 KB don't change.
    pub status: [u8; 2],
    control: u8,
    sent: Vec<u8>,
    response: u8,
    read_count: usize,
    can_write: bool,
    busy: u8,
}

pub fn random(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

impl Flash {
    pub fn new(mem: Vec<u8>) -> Self {
        Flash {
            mem,
            cut: None,
            operations: 0,
            allowed: Vec::new(),
            half_erased: None,
            status: [0; 2],
            control: 0x10,
            sent: Vec::new(),
            response: 0,
            read_count: 0,
            can_write: false,
            busy: 0,
        }
    }

    pub fn selected(&self) -> bool {
        self.control & 0x10 == 0
    }

    fn address(&self) -> usize {
        self.sent[1..4]
            .iter()
            .fold(0, |a, &x| a << 8 | usize::from(x))
    }

    /// One byte exchanged with the flash in the read direction.
    fn read_next(&mut self) {
        self.response = match self.sent[0] {
            0x05 => {
                let o = self.status[0] | u8::from(self.busy > 0);
                self.busy = self.busy.saturating_sub(1);
                o
            }
            0x3B => {
                assert_eq!(self.sent.len(), 5, "read without the dummy byte");
                let v = self.mem[(self.address() + self.read_count) % self.mem.len()];
                self.read_count += 1;
                v
            }
            0x35 => self.status[1],
            0x9F => {
                self.read_count += 1;
                [0x85, 0x60, 0x14][(self.read_count - 1) % 3]
            }
            c => panic!("read after command {c:#x}"),
        };
    }

    pub fn read_reg(&mut self, r: u32) -> u8 {
        match r {
            0 => {
                let v = self.response;
                if self.control & 1 != 0 {
                    self.read_next();
                }
                v
            }
            1 => self.control,
            _ => 0, // never busy
        }
    }

    pub fn write_reg(&mut self, r: u32, v: u8) -> Result<(), PowerCut> {
        match r {
            0 => {
                if !self.selected() {
                    self.control &= !0x10;
                    self.sent.clear();
                }
                if self.control & 2 != 0 || self.sent.first() == Some(&0x05) {
                    self.read_next();
                } else {
                    self.sent.push(v);
                }
            }
            1 => {
                let before = self.selected();
                self.control = v;
                if before && !self.selected() {
                    let r = self.execute();
                    self.sent.clear();
                    self.read_count = 0;
                    return r;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The chip executes the command when it is deselected.
    fn execute(&mut self) -> Result<(), PowerCut> {
        let Some(&cmd) = self.sent.first() else {
            return Ok(());
        };
        assert!(self.busy == 0, "command {cmd:#x} while the flash is busy");
        let (start, new_data) = match cmd {
            0x06 => {
                self.can_write = true;
                return Ok(());
            }
            0x05 | 0x35 | 0x9F | 0x3B => return Ok(()),
            0x01 => {
                assert!(self.can_write && self.sent.len() == 3);
                self.can_write = false;
                self.status = [self.sent[1], self.sent[2]];
                self.busy = 3;
                return Ok(());
            }
            0x20 => {
                assert_eq!(self.sent.len(), 4);
                (self.address() & !0xFFF, vec![0xFF; 4096])
            }
            0x02 => {
                let (a, d) = (self.address(), &self.sent[4..]);
                assert!(!d.is_empty() && a % 256 + d.len() <= 256, "crosses a page");
                let new_data = d.iter().zip(&self.mem[a..]).map(|(x, y)| x & y).collect();
                (a, new_data)
            }
            c => panic!("unexpected flash command: {c:#x}"),
        };
        assert!(self.can_write, "write without 0x06 first");
        self.can_write = false;
        let end = start + new_data.len();
        assert!(
            self.allowed
                .iter()
                .any(|p| p.start <= start && end <= p.end),
            "operation {cmd:#x} outside the allowed ranges: {start:#x}..{end:#x}"
        );
        if (self.status[0] & 0x7C != 0 || self.status[1] & 0x40 != 0) && start < 0x8_0000 {
            self.busy = 3;
            return Ok(()); // locked: the chip ignores it, without notice
        }
        let n = self.operations;
        self.operations += 1;
        let cut = self.cut.filter(|c| c.0 == n);
        match cut {
            Some((_, Phase::Before, _)) => return Err(PowerCut),
            Some((_, Phase::During, mut s)) => {
                self.half_erased = (cmd == 0x20).then_some(start);
                // Each bit that was going to change either changes or doesn't, at random.
                for (m, v) in self.mem[start..end].iter_mut().zip(&new_data) {
                    *m ^= (*m ^ v) & random(&mut s) as u8;
                }
                return Err(PowerCut);
            }
            _ => {}
        }
        self.mem[start..end].copy_from_slice(&new_data);
        self.busy = 3;
        if cut.is_some() {
            return Err(PowerCut);
        }
        Ok(())
    }
}
