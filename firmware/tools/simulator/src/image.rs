//! Image upload and readback (`04 10`–`04 1B`): the app's upload code against the image firmware,
//! with an 8 MB memory that enforces the rules of the real one and a radio that drops packets.

use std::time::Duration;

use gmk87_proto::frame_codec::FRAME_BYTES;
use gmk87_proto::project_upload::{upload_frames, FrameWrite};
use gmk87_proto::via::ViaPort;

use flasher::chip_copy::ViaPort as ChipViaPort;
use flasher::drawings::{self, read_images, BOOT_ANIMATION, SYSTEM};

use crate::cpu::{Cpu, Stop};
use crate::flash::random;
use crate::DELAY;

const RETURN_ADDR: u32 = 0x1_FFF0;
const BUSY_FN: u32 = 0x2001_4A88;
const ALLOW_FN: u32 = 0x2001_4A64;
const SELECT_FN: u32 = 0x2001_49D8;
const COMMAND_FN: u32 = 0x2001_5C44;
const WRITE_DMA_FN: u32 = 0x2000_FA74;
const READ_DMA_FN: u32 = 0x2001_60AC;
const DMA_END_FN: u32 = 0x2000_FD5C;
const BUFFER: u32 = 0x8_189C;
const FRAME_BUF: u32 = 0x8_251C;
const DMA: u32 = 0x8_0800 + 1452;
const ANIMATE_FN: u32 = 0x767C;
const USER_AREA: std::ops::Range<usize> = 0x26_0000..0x80_0000;
/// System images (clock, icons): only `04 21`/`04 22` touch these.
const SYSTEM_AREA: std::ops::Range<usize> = 0..0x4_0000;

pub struct Keyboard<'a, 'b> {
    cpu: &'a mut Cpu<'b>,
    pub external: Vec<u8>,
    busy: u32,
    allowed: bool,
    pending_read: Option<usize>,
    /// Chance in a thousand of losing the request, and the same of losing the response.
    losses: u64,
    seed: u64,
    response: Option<Vec<u8>>,
    requests: usize,
    /// The keyboard powers off at this request.
    power_off_at: Option<usize>,
    /// The screen corrupts the frame in RAM at this request.
    dirty_at: Option<usize>,
    erased: usize,
    /// Allows erasing and writing the system images (only in their own test).
    allow_system: bool,
}

impl<'a, 'b> Keyboard<'a, 'b> {
    fn new(cpu: &'a mut Cpu<'b>) -> Result<Self, Stop> {
        cpu.loose = true;
        cpu.write8(0x8_0800 + 1362, 0x5E)?; // image memory model
        cpu.write8(0x8_0800 + 1363, 0x16)?;
        let mut s = 4242;
        Ok(Keyboard {
            cpu,
            external: (0..0x80_0000).map(|_| random(&mut s) as u8).collect(),
            busy: 0,
            allowed: false,
            pending_read: None,
            losses: 0,
            seed: 1,
            response: None,
            requests: 0,
            power_off_at: None,
            dirty_at: None,
            erased: 0,
            allow_system: false,
        })
    }

    fn address(&mut self) -> Result<usize, Stop> {
        let b = |t: &mut Self, i| t.cpu.read8(BUFFER + i).map(usize::from);
        Ok(b(self, 1)? << 16 | b(self, 2)? << 8 | b(self, 3)?)
    }

    /// Runs a firmware routine, standing in for the image memory.
    fn call(&mut self, pc: u32) -> Result<Option<u32>, Stop> {
        let mut fetched = None;
        self.cpu.pc = pc;
        self.cpu.x[1] = RETURN_ADDR;
        let stops = [
            RETURN_ADDR,
            BUSY_FN,
            ALLOW_FN,
            SELECT_FN,
            COMMAND_FN,
            WRITE_DMA_FN,
            READ_DMA_FN,
            DMA_END_FN,
            0x7504,
        ];
        loop {
            let ctx = self.cpu.run_until(&stops, &[DELAY])?;
            let (a0, a1, a2) = (self.cpu.x[10], self.cpu.x[11], self.cpu.x[12]);
            match ctx {
                RETURN_ADDR => return Ok(fetched),
                BUSY_FN => {
                    self.cpu.x[10] = u32::from(self.busy > 0);
                    self.busy = self.busy.saturating_sub(1);
                }
                ALLOW_FN => {
                    assert_eq!(self.busy, 0, "write enable while the memory is busy");
                    self.allowed = true;
                }
                SELECT_FN => assert_eq!((a0, a1), (2, 0x140)),
                COMMAND_FN => {
                    assert_eq!((self.busy, a1, a2), (0, 0, 1));
                    match (self.cpu.read8(BUFFER)?, a0) {
                        (6, 1) => self.allowed = true,
                        (0xD8, 4) => {
                            let a = self.address()?;
                            let place = USER_AREA.contains(&a)
                                || self.allow_system && SYSTEM_AREA.contains(&a);
                            assert!(self.allowed && a % 0x1_0000 == 0 && place, "erase {a:#x}");
                            self.external[a..a + 0x1_0000].fill(0xFF);
                            (self.allowed, self.busy) = (false, 12);
                            self.erased += 1;
                        }
                        c => panic!("command {c:?}"),
                    }
                }
                WRITE_DMA_FN => {
                    assert_eq!(
                        (self.busy, a0, a1, self.cpu.read8(BUFFER)?),
                        (0, 1, BUFFER, 2)
                    );
                    let (a, n) = (self.address()?, a2 as usize - 4);
                    let place =
                        USER_AREA.contains(&a) || self.allow_system && SYSTEM_AREA.contains(&a);
                    assert!(self.allowed && place && a % 256 + n <= 256, "write {a:#x}");
                    for i in 0..n {
                        self.external[a + i] &= self.cpu.read8(BUFFER + 4 + i as u32)?;
                    }
                    (self.allowed, self.busy) = (false, 2);
                    self.cpu.write8(DMA, 0)?;
                }
                READ_DMA_FN => {
                    assert_eq!(
                        (self.busy, self.cpu.read8(DMA)?),
                        (0, 0),
                        "read while the memory is in use"
                    );
                    assert_eq!(a1 as usize, FRAME_BYTES);
                    self.cpu.write8(DMA, 0xFE)?;
                    self.pending_read = Some(a0 as usize);
                    fetched = Some(a0);
                }
                DMA_END_FN => assert_eq!(a0, 0x8_0800 + 836),
                _ => self.cpu.x[10] = 0,
            }
            self.cpu.pc = self.cpu.x[1];
        }
    }

    /// The DMA read finishes between one request and the next.
    fn finish_read(&mut self) -> Result<(), Stop> {
        if let Some(a) = self.pending_read.take() {
            for i in 0..FRAME_BYTES {
                self.cpu
                    .write8(FRAME_BUF + i as u32, self.external[a + i])?;
            }
            self.cpu.write8(DMA, 0xFF)?;
        }
        Ok(())
    }

    fn request(&mut self, p: &[u8]) -> Result<Vec<u8>, Stop> {
        for i in 0..32 {
            self.cpu
                .write8(0x9_2244 + i as u32, p.get(i).copied().unwrap_or(0))?;
        }
        self.cpu.write8(0x8_0C0F, 1)?;
        self.cpu.write8(0x8_0DC2, 1)?;
        let before = (
            self.cpu.x[2],
            self.cpu.x[8],
            self.cpu.x[9],
            self.cpu.x[18..28].to_vec(),
        );
        self.call(0x2001_B88C)?;
        let after = (
            self.cpu.x[2],
            self.cpu.x[8],
            self.cpu.x[9],
            self.cpu.x[18..28].to_vec(),
        );
        assert_eq!(before, after, "saved registers changed");
        let r = (0..32).map(|i| self.cpu.read8(0x9_2244 + i)).collect();
        self.finish_read()?;
        r
    }

    fn advance_time(&mut self, seconds: u32) {
        self.cpu.clock = self.cpu.clock.wrapping_add(seconds * 16_000_000);
    }

    /// One animation step; returns the frame it went to fetch.
    fn animate(&mut self) -> Result<Option<u32>, Stop> {
        self.cpu.write8(0x8_0C29, 0x7F)?;
        let tx = self.cpu.read8(0x8_0E10)?;
        self.cpu.write8(0x8_0E10, tx & !0x10)?;
        let r = self.call(ANIMATE_FN)?;
        self.finish_read()?;
        Ok(r.map(|a| (a >> 16) - 0x26))
    }
}

impl ViaPort for Keyboard<'_, '_> {
    fn write(&mut self, p: &[u8; 32]) -> gmk87_proto::Result<()> {
        self.response = None;
        self.requests += 1;
        if self.power_off_at.is_some_and(|n| self.requests >= n) {
            return Ok(());
        }
        if random(&mut self.seed) % 1000 < self.losses {
            return Ok(());
        }
        let r = self.request(p).unwrap_or_else(|e| panic!("{e:?}"));
        if random(&mut self.seed) % 1000 >= self.losses {
            self.response = Some(r);
        }
        Ok(())
    }

    fn read(&mut self, _: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        Ok(self.response.take())
    }
}

/// The system-image copy program talks to this keyboard.
impl ChipViaPort for Keyboard<'_, '_> {
    fn send(&mut self, p: &[u8; 32]) -> Result<(), String> {
        ViaPort::write(self, p).map_err(|e| e.to_string())?;
        // The screen draws something in the middle of the read: it changes the frame in RAM.
        if self.dirty_at == Some(self.requests) {
            let b = self.cpu.read8(FRAME_BUF + 60_000).unwrap();
            self.cpu.write8(FRAME_BUF + 60_000, b ^ 1).unwrap();
        }
        Ok(())
    }
    fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.response.take())
    }
}

/// Copies the system images and the boot animation, and checks byte by byte that nothing changed.
fn copy_drawings(t: &mut Keyboard) -> Result<(), String> {
    let before = t.external.clone();
    (t.losses, t.requests, t.erased) = (0, 0, 0);
    assert_eq!(drawings::identify(t)?, 9);
    let mut last = 0;
    let boot_anim = read_images(t, BOOT_ANIMATION, |n| last = n)?;
    assert!(boot_anim == before[BOOT_ANIMATION] && last == BOOT_ANIMATION.len());
    println!(
        "boot animation copy: {} identical bytes, {} packets",
        boot_anim.len(),
        t.requests
    );
    for (name, losses, dirty) in [
        ("perfect radio", 0, None),
        ("5% loss", 50, None),
        ("screen drawing midway", 0, Some(1000)),
    ] {
        (t.losses, t.requests, t.dirty_at) = (losses, 0, dirty);
        let system = read_images(t, SYSTEM, |_| {})?;
        assert!(system == before[SYSTEM], "{name}: copy differs");
        println!(
            "drawings copy, {name}: {} identical bytes, {} packets",
            system.len(),
            t.requests
        );
    }
    (t.losses, t.dirty_at) = (0, None);
    // Last accepted region: ends within the 8 MB.
    t.request(&[4, 0x10]).map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        t.request(&[4, 0x1A, 0xF0, 0x07])
            .map_err(|e| format!("{e:?}"))?[4],
        0
    );
    // Before the read finishes, no chunk is delivered.
    t.cpu.write8(DMA, 0xFE).map_err(|e| format!("{e:?}"))?;
    assert_eq!(t.request(&[4, 0x1B]).map_err(|e| format!("{e:?}"))?[4], 2);
    t.cpu.write8(DMA, 0xFF).map_err(|e| format!("{e:?}"))?;
    t.request(&[4, 0x17]).map_err(|e| format!("{e:?}"))?;
    assert!(
        t.external == before && t.erased == 0,
        "the copy changed the memory"
    );
    Ok(())
}

/// Lights and keys through the app's modules: what gets written is what the firmware starts using.
fn lights_and_keys(t: &mut Keyboard) -> Result<(), String> {
    use gmk87_proto::lighting::{self, Lighting, COLORS, LEDS, PER_KEY};
    let err_str = |e: gmk87_proto::Error| e.to_string();
    t.losses = 30;
    let config = |t: &mut Keyboard, i: u32| t.cpu.read8(0x8_0520 + i).unwrap();
    for effect in (0..19).chain([PER_KEY]) {
        let l = Lighting {
            effect,
            brightness: effect % 10,
            speed: effect % 5,
            rainbow: effect % 2 == 0,
            color: COLORS[usize::from(effect) + 100],
        };
        lighting::apply(t, &l).map_err(err_str)?;
        assert_eq!(lighting::read(t).map_err(err_str)?, l);
        assert_eq!(std::array::from_fn(|i| config(t, 6 + i as u32)), l.color);
    }
    let colors: [[u8; 3]; LEDS] = std::array::from_fn(|i| [i as u8, 200 - i as u8, 7 * i as u8]);
    lighting::set_key_colors(t, &colors).map_err(err_str)?;
    for (i, c) in colors.iter().flatten().enumerate() {
        assert_eq!(t.cpu.read8(0x8_0800 - 596 + i as u32).unwrap(), *c);
    }
    t.losses = 0;
    for bad in [
        &[4, 0x1C, 80, 6][..],
        &[4, 0x1C, 0, 0],
        &[4, 0x1C, 0, 10],
        &[4, 0x1D, 0, 0, 0, 19, 0, 0, 0],
        &[4, 0x1D, 0, 0, 0, 1, 10, 0, 0],
        &[4, 0x1D, 0, 0, 0, 1, 0, 5, 0],
        &[4, 0x1D, 0, 0, 0, 1, 0, 0, 2],
    ] {
        assert_eq!(
            t.request(bad).map_err(|e| format!("{e:?}"))?[4],
            1,
            "{bad:?}"
        );
    }
    // The path of the old versions: V0111 light commands.
    t.cpu.write8(0x8_0551, 11).map_err(|e| format!("{e:?}"))?;
    let l = Lighting {
        effect: 6,
        brightness: 5,
        speed: 3,
        rainbow: false,
        color: [255, 0, 0],
    };
    lighting::apply_via(t, &l).map_err(err_str)?;
    assert_eq!([1, 2, 3, 9, 47].map(|i| config(t, i)), [6, 5, 1, 0, 0]);
    assert_eq!([6, 7, 8].map(|i| config(t, i)), [255, 0, 0]);
    // Keys of the 4 layers.
    for (layer, base) in [(0u8, -196i32), (1, 44), (2, 284), (3, 524)] {
        lighting::set_key(t, layer, 46, 0x1234).map_err(err_str)?;
        let a = (0x8_0800 + base) as u32 + 92;
        assert_eq!(
            [t.cpu.read8(a).unwrap(), t.cpu.read8(a + 1).unwrap()],
            [0x12, 0x34]
        );
        lighting::set_key(t, layer, 46, 0x0004).map_err(err_str)?;
    }
    println!("lights and keys: 20 settings, 85 colors and the 4 layers checked in RAM; 7 invalid requests refused");
    Ok(())
}

/// Frames resembling real ones: flat background, a moving block and, in the last one, noise (a photo).
fn frames() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = (0..3)
        .map(|k| {
            (0..32400)
                .flat_map(|i| {
                    let (x, y) = (i % 240, i / 240);
                    let inside = (60 + k * 9..110 + k * 9).contains(&x) && (40..90).contains(&y);
                    if inside {
                        [0xD3, (x ^ y) as u8 & 7]
                    } else {
                        [0x10, 0x82]
                    }
                })
                .collect()
        })
        .collect();
    let mut s = 9;
    v.push((0..FRAME_BYTES).map(|_| random(&mut s) as u8).collect());
    v
}

pub fn run_tests(cpu: &mut Cpu) -> Result<(), String> {
    let describe = |e: Stop| format!("{e:?}");
    let flash = cpu.flash.mem.clone();
    let frames = frames();
    let mut t = Keyboard::new(cpu).map_err(describe)?;
    let original = t.external.clone();

    // Outside an upload, everything is refused except starting one.
    for sub in 0x11..=0x1B {
        assert_eq!(t.request(&[4, sub, 1, 1]).map_err(describe)?[4], 1);
    }
    t.request(&[4, 1, 2, 3, 2, 60, 0]).map_err(describe)?;
    assert!(t.animate().map_err(describe)?.is_some());

    for (name, losses) in [("perfect radio", 0), ("5% loss in each direction", 50)] {
        t.external.copy_from_slice(&original);
        (t.losses, t.requests) = (losses, 0);
        let positions = [0u8, 41, 42, 89];
        let writes: Vec<FrameWrite> = positions
            .iter()
            .zip(&frames)
            .map(|(&index, q)| FrameWrite { index, pixels: q })
            .collect();
        let mut last = 0.0;
        upload_frames(&mut t, &writes, |p| {
            assert!(p >= last, "progress went backwards");
            last = p;
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(last, 4.0);
        let mut expected = original.clone();
        for f in &writes {
            let a = USER_AREA.start + usize::from(f.index) * 0x1_0000;
            expected[a..a + 0x1_0000].fill(0xFF);
            expected[a..a + FRAME_BYTES].copy_from_slice(f.pixels);
        }
        assert!(
            t.external == expected,
            "{name}: memory differs from expected"
        );
        println!(
            "upload, {name}: 4 frames correct, the other 86 and the system ones intact, {} packets",
            t.requests
        );
    }
    t.losses = 0;
    assert!(
        t.animate().map_err(describe)?.is_some(),
        "the animation did not resume"
    );

    copy_drawings(&mut t)?;
    system_drawings_test(&mut t)?;
    lights_and_keys(&mut t)?;

    // Invalid positions and chunks.
    t.request(&[4, 0x10]).map_err(describe)?;
    let before = t.external.clone();
    let ram = |t: &mut Keyboard| {
        (0..FRAME_BYTES as u32)
            .map(|i| t.cpu.read8(FRAME_BUF + i))
            .collect::<Result<Vec<_>, _>>()
    };
    let frame = ram(&mut t).map_err(describe)?;
    for bad in [
        &[4, 0x13, 90][..],
        &[4, 0x13, 255],
        &[4, 0x15, 90, 0],
        &[4, 0x15, 0, 16],
        &[4, 0x16, 200],
        &[4, 0x11, 0x90, 0x7E, 0x40],       // pixel 32400
        &[4, 0x11, 0x8F, 0x7E, 0x81, 1, 2], // runs past the end
        &[4, 0x11, 5, 0, 0xC0, 6, 0],       // copies from before the start
        &[4, 0x11, 5, 0, 0xC0, 0, 0],
        &[4, 0x11, 0, 0, 0x3F, 0xFF, 0x7E], // literals larger than the packet
        &[4, 0x11, 0, 0, 0xBF, 0xFF, 0xFF],
        &[4, 0x19, 0, 15],
        &[4, 0x19, 250, 7],
        &[4, 0x19, 0, 0],
        &[4, 0x1A, 0xF1, 0x07], // runs past the end of the 8 MB
        &[4, 0x1A, 0xFF, 0xFF],
        &[4, 0x1B, 0x60, 0x09], // chunk 2400
        &[4, 0x1B, 0xFF, 0xFF],
    ] {
        assert_eq!(
            t.request(bad).map_err(describe)?[4],
            1,
            "accepted {bad:02x?}"
        );
    }
    assert!(t.external == before && ram(&mut t).map_err(describe)? == frame);

    // Pure garbage packets: they may or may not be accepted, but never write outside the frame and palette.
    let mut s = 31337;
    let outside = |t: &mut Keyboard| {
        [
            0x8_0000..0x8_0C00,
            0x9_2264..0x9_3000,
            0x9_3008..0x9_3100,
            0x9_3300..0x9_6000,
        ]
        .into_iter()
        .flatten()
        .map(|a| t.cpu.read8(a))
        .collect::<Result<Vec<_>, _>>()
    };
    let neighbors = outside(&mut t).map_err(describe)?;
    for i in 0..20_000 {
        let mut p: Vec<u8> = (0..32).map(|_| random(&mut s) as u8).collect();
        p[0] = 4;
        p[1] = [0x11, 0x18, 0x19][i % 3];
        if p[1] != 0x19 {
            p[3] &= 0x7F;
        }
        t.request(&p).map_err(describe)?;
    }
    assert!(
        outside(&mut t).map_err(describe)? == neighbors,
        "garbage wrote out of place"
    );

    // The computer vanishes midway: the screen freezes, and resumes after 10 s.
    t.advance_time(9);
    assert_eq!(t.animate().map_err(describe)?, None);
    t.advance_time(2);
    t.animate().map_err(describe)?;
    assert!(
        t.animate().map_err(describe)?.is_some(),
        "the screen did not resume on its own"
    );
    assert_eq!(t.request(&[4, 0x13, 0]).map_err(describe)?[4], 1);

    // The keyboard powers off at different points: only the frame in progress may come out corrupted.
    for cut in [3, 8, 30, 45, 60, 90] {
        t.external.copy_from_slice(&original);
        (t.requests, t.power_off_at) = (0, Some(cut));
        let writes = [
            FrameWrite {
                index: 10,
                pixels: &frames[0],
            },
            FrameWrite {
                index: 11,
                pixels: &frames[3],
            },
        ];
        assert!(upload_frames(&mut t, &writes, |_| {}).is_err());
        let a = USER_AREA.start + 10 * 0x1_0000;
        assert!(
            t.external[..a] == original[..a]
                && t.external[a + 0x2_0000..] == original[a + 0x2_0000..]
        );
        (t.power_off_at, t.busy, t.allowed) = (None, 0, false);
        t.cpu.write8(DMA, 0).map_err(describe)?;
    }
    assert!(t.cpu.flash.mem == flash, "touched the chip flash");
    println!("upload: 18 invalid requests refused, 20 thousand garbage packets contained, screen resumes on its own, 6 power-offs without affecting the other frames");
    Ok(())
}

// ---- System images (v7): the procedure the app should follow, as a reference ----

/// Sends a request and waits for the response to that same request (bytes 0-3), retrying if it doesn't come.
fn request(t: &mut Keyboard, p: &[u8]) -> Result<[u8; 32], String> {
    let mut q = [0u8; 32];
    q[..p.len()].copy_from_slice(p);
    for _ in 0..8 {
        ViaPort::write(t, &q).map_err(|e| e.to_string())?;
        if let Some(r) = ViaPort::read(t, Duration::from_millis(50)).map_err(|e| e.to_string())? {
            if r[..4] == q[..4] {
                return Ok(r.try_into().unwrap());
            }
        }
    }
    Err(format!("no response to {:02x?}", &q[..4]))
}

/// Waits for the memory to become free (`04 14`) and makes the request; `2` (busy) makes it wait again.
fn when_free(t: &mut Keyboard, p: &[u8]) -> Result<u8, String> {
    for _ in 0..1000 {
        if request(t, &[4, 0x14])?[4] == 0 {
            let r = request(t, p)?;
            if r[4] != 2 {
                return Ok(r[4]);
            }
        }
    }
    Err("memory always busy".into())
}

fn accepted(r: u8, what: &str) -> Result<(), String> {
    (r == 0)
        .then_some(())
        .ok_or(format!("{what}: refused ({r})"))
}

/// Puts 64,800 bytes into the keyboard's RAM (the same encoder used for frames).
fn load_ram(t: &mut Keyboard, data: &[u8]) -> Result<(), String> {
    let e = gmk87_proto::frame_codec::encode(data, None);
    if let Some(p) = &e.palette {
        for (i, colors) in p.chunks(14).enumerate() {
            let mut q = vec![4, 0x19, (i * 14) as u8, colors.len() as u8];
            colors.iter().for_each(|c| q.extend_from_slice(c));
            accepted(request(t, &q)?[4], "palette")?;
        }
    }
    let sub = if e.palette.is_some() { 0x18 } else { 0x11 };
    for (start, ops) in &e.chunks {
        let mut q = vec![4, sub];
        q.extend_from_slice(&start.to_le_bytes());
        q.extend_from_slice(ops);
        accepted(request(t, &q)?[4], "pixels")?;
    }
    Ok(())
}

/// CRC32 (without final inversion) of the first `n` bytes of RAM, via `04 12` with a size.
fn ram_sum(t: &mut Keyboard, n: u16) -> Result<u32, String> {
    let [a, b] = n.to_le_bytes();
    when_free(t, &[4, 0x12, a, b])?;
    let r = request(t, &[4, 0x12, a, b])?;
    accepted(r[4], "sum")?;
    Ok(u32::from_le_bytes([r[5], r[6], r[7], r[8]]))
}

/// Writes the 4 pages (256 KB) of system images and checks each one by re-reading it from memory.
fn write_system(t: &mut Keyboard, new_images: &[u8]) -> Result<(), String> {
    use gmk87_proto::project_upload::checksum;
    const A: usize = 15 * 4096;
    assert_eq!(new_images.len(), 0x4_0000);
    accepted(request(t, &[4, 0x10])?[4], "start")?;
    for p in 0..4u8 {
        let page = &new_images[usize::from(p) * 0x1_0000..][..0x1_0000];
        // Chunks 0-14 fit together in RAM.
        load_ram(t, &page[..FRAME_BYTES])?;
        if ram_sum(t, A as u16)? != checksum(&page[..A]) {
            return Err("RAM differs".into());
        }
        accepted(
            when_free(t, &[4, 0x21, p, 0, 0, b'S', b'Y', b'S'])?,
            "erase",
        )?;
        for k in 0..15u8 {
            accepted(
                when_free(t, &[4, 0x22, p, k, k, b'S', b'Y', b'S'])?,
                "write",
            )?;
        }
        // Chunk 15, from the start of RAM.
        let mut rest = page[A..].to_vec();
        rest.resize(FRAME_BYTES, 0);
        load_ram(t, &rest)?;
        if ram_sum(t, 4096)? != checksum(&page[A..]) {
            return Err("RAM differs (chunk 15)".into());
        }
        accepted(
            when_free(t, &[4, 0x22, p, 15, 0, b'S', b'Y', b'S'])?,
            "write 15",
        )?;
        // Verify by re-reading from memory: chunks 0-14 and then 15.
        for (pos, n, part) in [
            (u16::from(p) * 16, A, &page[..A]),
            (u16::from(p) * 16 + 15, 4096, &page[A..]),
        ] {
            let [a, b] = pos.to_le_bytes();
            accepted(when_free(t, &[4, 0x1A, a, b])?, "reread")?;
            if ram_sum(t, n as u16)? != checksum(part) {
                return Err(format!("page {p} written differently"));
            }
        }
    }
    accepted(request(t, &[4, 0x17])?[4], "finish")
}

fn system_drawings_test(t: &mut Keyboard) -> Result<(), String> {
    let describe = |e: Stop| format!("{e:?}");
    let original = t.external.clone();
    let mut s = 777;
    let new_images: Vec<u8> = (0..0x4_0000).map(|_| random(&mut s) as u8).collect();
    // Without the test's permission, the simulated memory would refuse (panic on) any write to the system area.
    t.allow_system = true;
    // Outside an upload, and with wrong requests, nothing happens.
    for bad in [
        &[4, 0x21, 0, 0, 0, b'S', b'Y', b'S'][..],
        &[4, 0x22, 0, 0, 0, b'S', b'Y', b'S'],
    ] {
        assert_eq!(
            t.request(bad).map_err(describe)?[4],
            1,
            "outside an upload: {bad:02x?}"
        );
    }
    t.request(&[4, 0x10]).map_err(describe)?;
    for bad in [
        &[4, 0x21, 4, 0, 0, b'S', b'Y', b'S'][..], // page 4 is the boot animation
        &[4, 0x21, 0, 0, 0, b'S', b'Y', b'X'],
        &[4, 0x21, 0],
        &[4, 0x22, 4, 0, 0, b'S', b'Y', b'S'],
        &[4, 0x22, 0, 16, 0, b'S', b'Y', b'S'],
        &[4, 0x22, 0, 0, 15, b'S', b'Y', b'S'], // 15 x 4 KB exceeds 64,800 bytes
        &[4, 0x22, 0, 0, 0, b'S', 0, b'S'],
        &[4, 0x12, 0x21, 0xFD], // sum of 64,801 bytes
    ] {
        assert_eq!(
            t.request(bad).map_err(describe)?[4],
            1,
            "accepted {bad:02x?}"
        );
    }
    t.request(&[4, 0x17]).map_err(describe)?;
    assert!(t.external == original, "refused request changed the memory");

    let mut total = 0;
    for (name, losses) in [("perfect radio", 0), ("5% loss in each direction", 50)] {
        t.external.copy_from_slice(&original);
        (t.losses, t.requests, t.erased) = (losses, 0, 0);
        write_system(t, &new_images)?;
        if losses == 0 {
            total = t.requests;
        }
        assert!(
            t.external[..0x4_0000] == new_images[..],
            "{name}: drawings differ"
        );
        assert!(
            t.external[0x4_0000..] == original[0x4_0000..],
            "{name}: touched the boot animation or the frames"
        );
        assert!(t.erased >= 4); // with packet loss, an erase may be repeated (harmless: nothing written yet)
        println!("system drawings, {name}: 256 KB written and verified, boot animation and frames intact, {} packets", t.requests);
    }
    t.losses = 0;

    // Power cuts at different points: only the page in progress may get corrupted, and repeating
    // the whole procedure fixes it.
    let mut cuts = 0;
    for cut in (5..total).step_by(total / 40) {
        t.external.copy_from_slice(&original);
        (t.requests, t.power_off_at) = (0, Some(cut));
        assert!(write_system(t, &new_images).is_err());
        assert!(
            t.external[0x4_0000..] == original[0x4_0000..],
            "cut {cut}: touched outside the system area"
        );
        let damaged = (0..4)
            .filter(|&p| {
                let r = p * 0x1_0000..(p + 1) * 0x1_0000;
                t.external[r.clone()] != original[r.clone()]
                    && t.external[r.clone()] != new_images[r]
            })
            .count();
        assert!(damaged <= 1, "cut {cut}: {damaged} half-written pages");
        // Power back on: RAM is lost (no upload, no read, memory free).
        (t.power_off_at, t.busy, t.allowed, t.pending_read) = (None, 0, false, None);
        t.cpu.write8(DMA, 0).map_err(describe)?;
        for i in 0..8 {
            t.cpu.write8(0x9_3000 + i, 0).map_err(describe)?;
        }
        t.requests = 0;
        write_system(t, &new_images)?;
        assert!(
            t.external[..0x4_0000] == new_images[..]
                && t.external[0x4_0000..] == original[0x4_0000..]
        );
        cuts += 1;
    }
    t.external.copy_from_slice(&original);
    t.allow_system = false;
    println!("system drawings: 10 invalid requests refused; {cuts} power cuts, at most 1 half-written page, and repeating fixes it");
    Ok(())
}
