//! Video over the cable (`0x10` of `FF1C`): the app's encoder against the image's code.

use std::time::Duration;

use gmk87_proto::video::{Video, HEIGHT, WIDTH};
use gmk87_proto::{Packet, Transport};

use crate::cpu::{Cpu, Parada};
use crate::flash::sorteia;

const PACOTE: u32 = 0x8_1B94;
const QUADRO: u32 = 0x8_251C;
const DMA: u32 = 0x8_0800 + 1452;
/// Command entry in the main loop's table (copy in flash).
const TABELA: u32 = 0x2002_1110 + 4 * 0x10;
const RESPONDE: u32 = 0x8BCC;
const SEGUE: u32 = 0x8BF4;
const LCD: u32 = 0x7464;
const REDESENHA: u32 = 0x2001_D1FC;
const FIM_DMA: u32 = 0x2000_FD5C;

struct Cabo<'a, 'b> {
    cpu: &'a mut Cpu<'b>,
    resposta: Option<Vec<u8>>,
    lcd: Vec<u8>,
    pacotes: usize,
    ocupadas: usize,
}

impl Cabo<'_, '_> {
    fn roda(&mut self, p: &Packet) -> Result<(), Parada> {
        for (i, &b) in p.iter().enumerate() {
            self.cpu.grava8(PACOTE + i as u32, b)?;
        }
        let mut entrada = 0;
        for i in 0..4 {
            entrada |= u32::from(self.cpu.le8(TABELA + i)?) << (8 * i);
        }
        let salvos = |c: &Cpu| (c.x[2], c.x[3], c.x[8], c.x[9], c.x[18..28].to_vec());
        let antes = salvos(self.cpu);
        self.cpu.pc = entrada;
        loop {
            let onde = self
                .cpu
                .roda_ate(&[RESPONDE, SEGUE, LCD, REDESENHA, FIM_DMA], &[])?;
            match onde {
                RESPONDE => {
                    self.resposta = Some(
                        (0..8)
                            .map(|i| self.cpu.le8(PACOTE + i))
                            .collect::<Result<_, _>>()?,
                    );
                    break;
                }
                SEGUE => break,
                LCD => {
                    assert_eq!(self.cpu.x[10..15], [0, 0, 240, 135, QUADRO]);
                    assert_eq!(self.cpu.le8(DMA)?, 0, "LCD com a SPI em uso");
                    self.lcd = (0..64800)
                        .map(|i| self.cpu.le8(QUADRO + i))
                        .collect::<Result<_, _>>()?;
                    // The transfer takes a while; the next request still finds it in progress.
                    self.cpu.grava8(DMA, 0xFD)?;
                    self.ocupadas = 2;
                }
                _ => {}
            }
            self.cpu.pc = self.cpu.x[1];
        }
        assert_eq!(antes, salvos(self.cpu), "registradores do laço mudaram");
        if self.ocupadas > 0 {
            self.ocupadas -= 1;
            if self.ocupadas == 0 {
                self.cpu.grava8(DMA, 0)?;
            }
        }
        Ok(())
    }
}

impl Transport for &mut Cabo<'_, '_> {
    fn write(&mut self, p: &Packet) -> gmk87_proto::Result<()> {
        self.pacotes += 1;
        self.roda(p).unwrap_or_else(|e| panic!("{e:?}"));
        Ok(())
    }
    fn read(&mut self, _: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        Ok(self.resposta.take())
    }
}

pub fn testa(cpu: &mut Cpu) -> Result<(), String> {
    let texto = |e: Parada| format!("{e:?}");
    cpu.solto = true;
    cpu.grava8(DMA, 0).map_err(texto)?;
    let flash = cpu.flash.mem.clone();
    let vizinhos = |c: &mut Cpu| {
        [
            0x8_0000..0x8_0DA0u32,
            0x8_1BD4..0x8_251C,
            0x9_223C..0x9_3000,
            0x9_3300..0x9_6000,
        ]
        .into_iter()
        .flatten()
        .map(|a| c.le8(a))
        .collect::<Result<Vec<_>, _>>()
    };
    let antes = vizinhos(cpu).map_err(texto)?;
    let mut cabo = Cabo {
        cpu,
        resposta: None,
        lcd: Vec::new(),
        pacotes: 0,
        ocupadas: 0,
    };
    let cores: [[u8; 3]; 256] = std::array::from_fn(|i| [i as u8, (i * 7) as u8, 255 - i as u8]);
    let mut v = Video::begin(&mut cabo).map_err(|e| e.to_string())?;
    v.set_palette(&cores).map_err(|e| e.to_string())?;
    // Two colors per block: it reproduces the image exactly, and the screen shows that.
    let quadro: Vec<u8> = (0..WIDTH * HEIGHT)
        .map(|i| {
            if (i % WIDTH / 5 + i / WIDTH / 3) % 2 == 0 {
                (i / 4 % 60 / 20 * 80) as u8
            } else {
                250
            }
        })
        .collect();
    let mut voltas = 0;
    while v.frame(&quadro, 45).map_err(|e| e.to_string())? > 0 {
        voltas += 1;
        assert!(voltas < 50);
    }
    v.end().map_err(|e| e.to_string())?;
    let pixel = |c: u8| {
        let [r, g, b] = cores[usize::from(c)];
        (u16::from(r >> 3) << 11 | u16::from(g >> 2) << 5 | u16::from(b >> 3)).to_be_bytes()
    };
    let mut certo = vec![0; 64800];
    for (i, &c) in quadro.iter().enumerate() {
        certo[480 + 2 * i..][..2].copy_from_slice(&pixel(c));
    }
    assert!(cabo.lcd == certo, "a tela não mostra o quadro");
    let pacotes = cabo.pacotes;

    // Garbage: nothing may be written outside the frame, palette, packet and state.
    let mut s = 77;
    for i in 0..20_000 {
        let mut p: Packet = std::array::from_fn(|_| sorteia(&mut s) as u8);
        (p[0], p[3]) = (4, 0x10);
        p[5] = if i == 0 { 0 } else { [1, 2, 2, 3, 9][i % 5] };
        if i % 3 == 0 {
            p[7] &= 7;
            p[4] = 55;
        }
        cabo.roda(&p).map_err(texto)?;
    }
    let cpu = cabo.cpu;
    assert!(
        vizinhos(cpu).map_err(texto)? == antes,
        "escreveu fora do lugar"
    );
    assert!(cpu.flash.mem == flash);
    cpu.grava8(0x9_3000, 0).map_err(texto)?;
    cpu.grava8(DMA, 0).map_err(texto)?;
    println!("vídeo: imagem exata em {voltas} quadros e {pacotes} pacotes; 20 mil pacotes de lixo contidos; nada gravado");
    Ok(())
}
