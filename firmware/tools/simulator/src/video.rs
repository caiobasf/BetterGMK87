//! Video over the cable (`0x10` of `FF1C`): the app's encoder against the image's code.

use std::time::Duration;

use gmk87_proto::video::{Video, HEIGHT, WIDTH};
use gmk87_proto::{Packet, Transport};

use crate::cpu::{Cpu, Stop};
use crate::flash::random;

const PACKET_BUF: u32 = 0x8_1B94;
const FRAME_BUF: u32 = 0x8_251C;
const DMA: u32 = 0x8_0800 + 1452;
/// Command entry in the main loop's table (copy in flash).
const CMD_TABLE: u32 = 0x2002_1110 + 4 * 0x10;
const RESPOND_ADDR: u32 = 0x8BCC;
const CONTINUE_ADDR: u32 = 0x8BF4;
const LCD: u32 = 0x7464;
const REDRAW_FN: u32 = 0x2001_D1FC;
const DMA_END_FN: u32 = 0x2000_FD5C;

struct Cable<'a, 'b> {
    cpu: &'a mut Cpu<'b>,
    response: Option<Vec<u8>>,
    lcd: Vec<u8>,
    packets: usize,
    busy_count: usize,
}

impl Cable<'_, '_> {
    fn run(&mut self, p: &Packet) -> Result<(), Stop> {
        for (i, &b) in p.iter().enumerate() {
            self.cpu.write8(PACKET_BUF + i as u32, b)?;
        }
        let mut entry = 0;
        for i in 0..4 {
            entry |= u32::from(self.cpu.read8(CMD_TABLE + i)?) << (8 * i);
        }
        let saved_regs = |c: &Cpu| (c.x[2], c.x[3], c.x[8], c.x[9], c.x[18..28].to_vec());
        let before = saved_regs(self.cpu);
        self.cpu.pc = entry;
        loop {
            let at_pc = self.cpu.run_until(
                &[RESPOND_ADDR, CONTINUE_ADDR, LCD, REDRAW_FN, DMA_END_FN],
                &[],
            )?;
            match at_pc {
                RESPOND_ADDR => {
                    self.response = Some(
                        (0..8)
                            .map(|i| self.cpu.read8(PACKET_BUF + i))
                            .collect::<Result<_, _>>()?,
                    );
                    break;
                }
                CONTINUE_ADDR => break,
                LCD => {
                    assert_eq!(self.cpu.x[10..15], [0, 0, 240, 135, FRAME_BUF]);
                    assert_eq!(self.cpu.read8(DMA)?, 0, "LCD while the SPI is in use");
                    self.lcd = (0..64800)
                        .map(|i| self.cpu.read8(FRAME_BUF + i))
                        .collect::<Result<_, _>>()?;
                    // The transfer takes a while; the next request still finds it in progress.
                    self.cpu.write8(DMA, 0xFD)?;
                    self.busy_count = 2;
                }
                _ => {}
            }
            self.cpu.pc = self.cpu.x[1];
        }
        assert_eq!(before, saved_regs(self.cpu), "loop registers changed");
        if self.busy_count > 0 {
            self.busy_count -= 1;
            if self.busy_count == 0 {
                self.cpu.write8(DMA, 0)?;
            }
        }
        Ok(())
    }
}

impl Transport for &mut Cable<'_, '_> {
    fn write(&mut self, p: &Packet) -> gmk87_proto::Result<()> {
        self.packets += 1;
        self.run(p).unwrap_or_else(|e| panic!("{e:?}"));
        Ok(())
    }
    fn read(&mut self, _: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        Ok(self.response.take())
    }
}

pub fn run_tests(cpu: &mut Cpu) -> Result<(), String> {
    let describe = |e: Stop| format!("{e:?}");
    cpu.loose = true;
    cpu.write8(DMA, 0).map_err(describe)?;
    let flash = cpu.flash.mem.clone();
    let neighbors = |c: &mut Cpu| {
        [
            0x8_0000..0x8_0DA0u32,
            0x8_1BD4..0x8_251C,
            0x9_223C..0x9_3000,
            0x9_3300..0x9_6000,
        ]
        .into_iter()
        .flatten()
        .map(|a| c.read8(a))
        .collect::<Result<Vec<_>, _>>()
    };
    let before = neighbors(cpu).map_err(describe)?;
    let mut cable = Cable {
        cpu,
        response: None,
        lcd: Vec::new(),
        packets: 0,
        busy_count: 0,
    };
    let colors: [[u8; 3]; 256] = std::array::from_fn(|i| [i as u8, (i * 7) as u8, 255 - i as u8]);
    let mut v = Video::begin(&mut cable).map_err(|e| e.to_string())?;
    v.set_palette(&colors).map_err(|e| e.to_string())?;
    // Two colors per block: it reproduces the image exactly, and the screen shows that.
    let frame: Vec<u8> = (0..WIDTH * HEIGHT)
        .map(|i| {
            if (i % WIDTH / 5 + i / WIDTH / 3).is_multiple_of(2) {
                (i / 4 % 60 / 20 * 80) as u8
            } else {
                250
            }
        })
        .collect();
    let mut rounds = 0;
    while v.frame(&frame, 45).map_err(|e| e.to_string())? > 0 {
        rounds += 1;
        assert!(rounds < 50);
    }
    v.end().map_err(|e| e.to_string())?;
    let pixel = |c: u8| {
        let [r, g, b] = colors[usize::from(c)];
        (u16::from(r >> 3) << 11 | u16::from(g >> 2) << 5 | u16::from(b >> 3)).to_be_bytes()
    };
    let mut expected = vec![0; 64800];
    for (i, &c) in frame.iter().enumerate() {
        expected[480 + 2 * i..][..2].copy_from_slice(&pixel(c));
    }
    assert!(cable.lcd == expected, "the screen does not show the frame");
    let packets = cable.packets;

    // Garbage: nothing may be written outside the frame, palette, packet and state.
    let mut s = 77;
    for i in 0..20_000 {
        let mut p: Packet = std::array::from_fn(|_| random(&mut s) as u8);
        (p[0], p[3]) = (4, 0x10);
        p[5] = if i == 0 { 0 } else { [1, 2, 2, 3, 9][i % 5] };
        if i % 3 == 0 {
            p[7] &= 7;
            p[4] = 55;
        }
        cable.run(&p).map_err(describe)?;
    }
    let cpu = cable.cpu;
    assert!(
        neighbors(cpu).map_err(describe)? == before,
        "wrote out of place"
    );
    assert!(cpu.flash.mem == flash);
    cpu.write8(0x9_3000, 0).map_err(describe)?;
    cpu.write8(DMA, 0).map_err(describe)?;
    println!("video: exact image in {rounds} frames and {packets} packets; 20 thousand garbage packets contained; nothing written");
    Ok(())
}
