//! Processador RV32IMC + as instruções Andes que o firmware usa, com a RAM, a flash mapeada em
//! `0x20000000` e os registradores da flash. Instrução ou endereço desconhecido é erro, não palpite.

use crate::flash::{Corte, Flash};

const XIP: u32 = 0x2000_0000;
const RAM_CODIGO: u32 = 0x2_0000;
const RAM_DADOS: u32 = 0x8_0000;
const FIM_DADOS: u32 = 0xA_0000;

#[derive(Debug)]
pub enum Parada {
    Corte,
    Erro(String),
}

impl From<Corte> for Parada {
    fn from(_: Corte) -> Self {
        Parada::Corte
    }
}

pub struct Cpu<'a> {
    pub x: [u32; 32],
    pub pc: u32,
    codigo: Vec<u8>,
    dados: Vec<u8>,
    csr: Vec<u32>,
    pub flash: &'a mut Flash,
    /// Banco de onde o chip ligou.
    banco: u32,
    /// Aceita registradores que o simulador não modela: guardam o que foi escrito (o relógio anda).
    pub solto: bool,
    regs: std::collections::HashMap<u32, u8>,
    pub relogio: u32,
}

fn sx(v: u32, bits: u32) -> u32 {
    (((v << (32 - bits)) as i32) >> (32 - bits)) as u32
}

fn b(w: u32, hi: u32, lo: u32) -> u32 {
    (w >> lo) & ((1u64 << (hi - lo + 1)) - 1) as u32
}

impl<'a> Cpu<'a> {
    pub fn nova(flash: &'a mut Flash, banco: u32) -> Self {
        Cpu {
            x: [0; 32],
            pc: XIP,
            // Lixo na RAM: nada pode depender de ela começar zerada.
            codigo: vec![0xA5; RAM_CODIGO as usize],
            dados: vec![0xA5; (FIM_DADOS - RAM_DADOS) as usize],
            csr: vec![0; 4096],
            flash,
            banco,
            solto: false,
            regs: Default::default(),
            relogio: 0,
        }
    }

    fn erro<T>(&self, o_que: &str, v: u32) -> Result<T, Parada> {
        Err(Parada::Erro(format!(
            "{o_que} {v:#010x} em pc {:#010x}",
            self.pc
        )))
    }

    pub fn le8(&mut self, a: u32) -> Result<u8, Parada> {
        Ok(match a {
            0..RAM_CODIGO => self.codigo[a as usize],
            RAM_DADOS..FIM_DADOS => self.dados[(a - RAM_DADOS) as usize],
            XIP..0x2004_0000 => {
                if self.flash.selecionada() {
                    return self.erro("execução da flash durante um comando a ela:", a);
                }
                self.flash.mem[(a - XIP + self.banco) as usize]
            }
            0x8014_0100..=0x8014_0103 => self.flash.le_reg(a & 3),
            0x8014_0104 => (self.banco >> 12) as u8,
            0x8014_0105 => 0,
            0x8014_0328 => 1 << 3,
            0x8014_0200..=0x8014_0203 if self.solto => {
                self.relogio = self.relogio.wrapping_add(4);
                self.relogio.to_le_bytes()[(a & 3) as usize]
            }
            0x8010_0000..0x8020_0000 if self.solto => self.regs.get(&a).copied().unwrap_or(0),
            _ => return self.erro("leitura fora do mapa:", a),
        })
    }

    pub fn grava8(&mut self, a: u32, v: u8) -> Result<(), Parada> {
        match a {
            0..RAM_CODIGO => self.codigo[a as usize] = v,
            RAM_DADOS..FIM_DADOS => self.dados[(a - RAM_DADOS) as usize] = v,
            0x8014_0100..=0x8014_0103 => self.flash.grava_reg(a & 3, v)?,
            // Registradores do início do boot e do controlador de interrupções: sem efeito aqui.
            0x8010_0C01 | 0xE400_0000..0xE400_0004 | 0xE420_0000..0xE420_0004 => {}
            0x8010_0000..0x8020_0000 if self.solto => {
                self.regs.insert(a, v);
            }
            _ => return self.erro("escrita fora do mapa:", a),
        }
        Ok(())
    }

    fn le(&mut self, a: u32, n: u32) -> Result<u32, Parada> {
        let mut v = 0;
        for i in 0..n {
            v |= u32::from(self.le8(a.wrapping_add(i))?) << (8 * i);
        }
        Ok(v)
    }

    fn grava(&mut self, a: u32, v: u32, n: u32) -> Result<(), Parada> {
        for i in 0..n {
            self.grava8(a.wrapping_add(i), (v >> (8 * i)) as u8)?;
        }
        Ok(())
    }

    /// Executa até `pc` chegar em `fim`. Chamadas a `pular` voltam na hora.
    pub fn roda(&mut self, fim: u32, pular: &[u32]) -> Result<u32, Parada> {
        self.roda_ate(&[fim], pular)
    }

    /// Como `roda`, com mais de um fim possível; devolve onde parou.
    pub fn roda_ate(&mut self, fins: &[u32], pular: &[u32]) -> Result<u32, Parada> {
        for _ in 0..60_000_000 {
            if fins.contains(&self.pc) {
                return Ok(self.pc);
            }
            if pular.contains(&self.pc) {
                self.pc = self.x[1];
                continue;
            }
            self.passo()?;
            self.x[0] = 0;
        }
        self.erro("não terminou; último ra", self.x[1])
    }

    fn passo(&mut self) -> Result<(), Parada> {
        let h = self.le(self.pc, 2)?;
        if h & 3 != 3 {
            let w = match expande(h) {
                Some(w) => w,
                None => return self.erro("instrução curta desconhecida", h),
            };
            return self.executa(w, 2);
        }
        let w = h | self.le(self.pc + 2, 2)? << 16;
        self.executa(w, 4)
    }

    fn executa(&mut self, w: u32, tam: u32) -> Result<(), Parada> {
        let (rd, rs1, rs2) = (
            b(w, 11, 7) as usize,
            b(w, 19, 15) as usize,
            b(w, 24, 20) as usize,
        );
        let (f3, f7) = (b(w, 14, 12), b(w, 31, 25));
        let (v1, v2) = (self.x[rs1], self.x[rs2]);
        let imm_i = sx(w >> 20, 12);
        let imm_s = sx(f7 << 5 | b(w, 11, 7), 12);
        let mut prox = self.pc.wrapping_add(tam);
        match w & 0x7F {
            0x37 => self.x[rd] = w & 0xFFFF_F000,
            0x17 => self.x[rd] = self.pc.wrapping_add(w & 0xFFFF_F000),
            0x6F => {
                let i = b(w, 31, 31) << 20
                    | b(w, 19, 12) << 12
                    | b(w, 20, 20) << 11
                    | b(w, 30, 21) << 1;
                self.x[rd] = prox;
                prox = self.pc.wrapping_add(sx(i, 21));
            }
            0x67 => {
                self.x[rd] = prox;
                prox = v1.wrapping_add(imm_i) & !1;
            }
            0x63 => {
                let vai = match f3 {
                    0 => v1 == v2,
                    1 => v1 != v2,
                    4 => (v1 as i32) < v2 as i32,
                    5 => v1 as i32 >= v2 as i32,
                    6 => v1 < v2,
                    7 => v1 >= v2,
                    _ => return self.erro("desvio", w),
                };
                if vai {
                    let i = b(w, 31, 31) << 12
                        | b(w, 7, 7) << 11
                        | b(w, 30, 25) << 5
                        | b(w, 11, 8) << 1;
                    prox = self.pc.wrapping_add(sx(i, 13));
                }
            }
            0x03 => {
                let a = v1.wrapping_add(imm_i);
                self.x[rd] = match f3 {
                    0 => sx(self.le(a, 1)?, 8),
                    1 => sx(self.le(a, 2)?, 16),
                    2 => self.le(a, 4)?,
                    4 => self.le(a, 1)?,
                    5 => self.le(a, 2)?,
                    _ => return self.erro("leitura", w),
                };
            }
            0x23 if f3 < 3 => self.grava(v1.wrapping_add(imm_s), v2, 1 << f3)?,
            0x13 | 0x33 => {
                let reg = w & 0x7F == 0x33;
                let o = if reg { v2 } else { imm_i };
                let sh = o & 31;
                self.x[rd] = if reg && f7 == 1 {
                    match f3 {
                        0 => v1.wrapping_mul(o),
                        3 => ((u64::from(v1) * u64::from(o)) >> 32) as u32,
                        5 => v1.checked_div(o).unwrap_or(u32::MAX),
                        7 => v1.checked_rem(o).unwrap_or(v1),
                        _ => return self.erro("multiplicação", w),
                    }
                } else {
                    match f3 {
                        0 if reg && f7 == 0x20 => v1.wrapping_sub(o),
                        0 => v1.wrapping_add(o),
                        1 => v1 << sh,
                        2 => u32::from((v1 as i32) < o as i32),
                        3 => u32::from(v1 < o),
                        4 => v1 ^ o,
                        5 if f7 == 0x20 => ((v1 as i32) >> sh) as u32,
                        5 => v1 >> sh,
                        6 => v1 | o,
                        _ => v1 & o,
                    }
                };
            }
            0x0F => {}
            0x73 if f3 != 0 => {
                let c = (w >> 20) as usize;
                let velho = self.csr[c];
                let o = if f3 >= 4 { rs1 as u32 } else { v1 };
                self.csr[c] = match f3 & 3 {
                    1 => o,
                    2 => velho | o,
                    _ => velho & !o,
                };
                self.x[rd] = velho;
            }
            0x0B | 0x2B => self.andes_gp(w)?,
            0x5B => {
                let desvio = self.pc.wrapping_add(sx(
                    b(w, 31, 31) << 10 | b(w, 29, 25) << 5 | b(w, 11, 8) << 1,
                    11,
                ));
                match f3 {
                    5 | 6 => {
                        let c = b(w, 30, 30) << 6 | b(w, 7, 7) << 5 | b(w, 24, 20);
                        if (v1 == c) == (f3 == 5) {
                            prox = desvio;
                        }
                    }
                    7 => {
                        let bit = b(w, 7, 7) << 5 | b(w, 24, 20);
                        if v1 >> bit & 1 == b(w, 30, 30) {
                            prox = desvio;
                        }
                    }
                    2 | 3 => {
                        let (msb, lsb) = (b(w, 31, 26), b(w, 25, 20));
                        // msb < lsb desloca para a esquerda: rs[lsb-msb:0] vai para rd[lsb:msb];
                        // com msb 0, só o bit 0 vai para rd[lsb].
                        let (v, bits, desloca) = match msb {
                            _ if msb >= lsb => (b(v1, msb, lsb), msb - lsb + 1, 0),
                            0 => (v1 & 1, 1, lsb),
                            _ => (b(v1, lsb - msb, 0), lsb - msb + 1, msb),
                        };
                        self.x[rd] = if f3 == 3 { sx(v, bits) } else { v } << desloca;
                    }
                    0 if (5..=7).contains(&f7) => {
                        self.x[rd] = v1.wrapping_add(v2 << (f7 - 4));
                    }
                    _ => return self.erro("instrução Andes", w),
                }
            }
            // Extensão DSP da Andes: rd ± rs1 × rs2. Confere com o uso no código (resto por 20 em
            // 0x2001c6b8, índice × 20 em 0x2001c6d8).
            0x7F if f3 == 1 && f7 == 0x62 => {
                self.x[rd] = self.x[rd].wrapping_add(v1.wrapping_mul(v2));
            }
            0x7F if f3 == 1 && f7 == 0x63 => {
                self.x[rd] = self.x[rd].wrapping_sub(v1.wrapping_mul(v2));
            }
            _ => return self.erro("instrução", w),
        }
        self.pc = prox;
        Ok(())
    }

    fn andes_gp(&mut self, w: u32) -> Result<(), Parada> {
        let gp = self.x[3];
        let (rd, rs2, f3) = (b(w, 11, 7) as usize, b(w, 24, 20) as usize, b(w, 14, 12));
        let alto = b(w, 16, 15) << 15 | b(w, 19, 17) << 12;
        let carga = b(w, 31, 31) << 17 | alto | b(w, 20, 20) << 11 | b(w, 30, 21) << 1;
        let grava =
            b(w, 31, 31) << 17 | alto | b(w, 7, 7) << 11 | b(w, 30, 25) << 5 | b(w, 11, 8) << 1;
        let em = |i: u32, bits| gp.wrapping_add(sx(i, bits));
        if w & 0x7F == 0x0B {
            let bit0 = b(w, 14, 14);
            match f3 & 3 {
                0 => self.x[rd] = sx(self.le(em(carga | bit0, 18), 1)?, 8),
                1 => self.x[rd] = em(carga | bit0, 18),
                2 => self.x[rd] = self.le(em(carga | bit0, 18), 1)?,
                _ => self.grava(em(grava | bit0, 18), self.x[rs2], 1)?,
            }
            return Ok(());
        }
        match f3 {
            1 => self.x[rd] = sx(self.le(em(carga, 18), 2)?, 16),
            5 => self.x[rd] = self.le(em(carga, 18), 2)?,
            0 => self.grava(em(grava, 18), self.x[rs2], 2)?,
            2 => {
                let i = b(w, 31, 31) << 18
                    | b(w, 21, 21) << 17
                    | alto
                    | b(w, 20, 20) << 11
                    | b(w, 30, 22) << 2;
                self.x[rd] = self.le(em(i, 19), 4)?;
            }
            4 => {
                let i = b(w, 31, 31) << 18
                    | b(w, 8, 8) << 17
                    | alto
                    | b(w, 7, 7) << 11
                    | b(w, 30, 25) << 5
                    | b(w, 11, 9) << 2;
                self.grava(em(i, 19), self.x[rs2], 4)?;
            }
            _ => return self.erro("acesso Andes por gp", w),
        }
        Ok(())
    }
}

/// Instrução de 16 bits -> a equivalente de 32.
fn expande(h: u32) -> Option<u32> {
    let i_ = |imm: u32, rs1: u32, f3: u32, rd: u32, op: u32| {
        Some((imm & 0xFFF) << 20 | rs1 << 15 | f3 << 12 | rd << 7 | op)
    };
    let s_ = |imm: u32, rs2: u32, rs1: u32, f3: u32| {
        Some(b(imm, 11, 5) << 25 | rs2 << 20 | rs1 << 15 | f3 << 12 | b(imm, 4, 0) << 7 | 0x23)
    };
    let r_ = |f7: u32, rs2: u32, rs1: u32, f3: u32, rd: u32| {
        Some(f7 << 25 | rs2 << 20 | rs1 << 15 | f3 << 12 | rd << 7 | 0x33)
    };
    let j_ = |imm: u32, rd: u32| {
        Some(
            b(imm, 20, 20) << 31
                | b(imm, 10, 1) << 21
                | b(imm, 11, 11) << 20
                | b(imm, 19, 12) << 12
                | rd << 7
                | 0x6F,
        )
    };
    let (rd, rs2) = (b(h, 11, 7), b(h, 6, 2));
    let (ra, rb) = (8 + b(h, 9, 7), 8 + b(h, 4, 2));
    let i6 = sx(b(h, 12, 12) << 5 | rs2, 6);
    let sh = b(h, 12, 12) << 5 | rs2;
    match (h & 3, b(h, 15, 13)) {
        (0, 0) => {
            let i = b(h, 10, 7) << 6 | b(h, 12, 11) << 4 | b(h, 5, 5) << 3 | b(h, 6, 6) << 2;
            (i != 0).then_some(())?;
            i_(i, 2, 0, rb, 0x13)
        }
        (0, 2 | 6) => {
            let i = b(h, 5, 5) << 6 | b(h, 12, 10) << 3 | b(h, 6, 6) << 2;
            if b(h, 15, 13) == 2 {
                i_(i, ra, 2, rb, 0x03)
            } else {
                s_(i, rb, ra, 2)
            }
        }
        (1, 0) => i_(i6, rd, 0, rd, 0x13),
        (1, 1 | 5) => {
            let i = b(h, 12, 12) << 11
                | b(h, 8, 8) << 10
                | b(h, 10, 9) << 8
                | b(h, 6, 6) << 7
                | b(h, 7, 7) << 6
                | b(h, 2, 2) << 5
                | b(h, 11, 11) << 4
                | b(h, 5, 3) << 1;
            j_(sx(i, 12), u32::from(b(h, 15, 13) == 1))
        }
        (1, 2) => i_(i6, 0, 0, rd, 0x13),
        (1, 3) if rd == 2 => {
            let i = b(h, 12, 12) << 9
                | b(h, 4, 3) << 7
                | b(h, 5, 5) << 6
                | b(h, 2, 2) << 5
                | b(h, 6, 6) << 4;
            i_(sx(i, 10), 2, 0, 2, 0x13)
        }
        (1, 3) => Some(i6 << 12 | rd << 7 | 0x37),
        (1, 4) => match b(h, 11, 10) {
            0 => i_(sh, ra, 5, ra, 0x13),
            1 => i_(0x400 | sh, ra, 5, ra, 0x13),
            2 => i_(i6, ra, 7, ra, 0x13),
            _ if b(h, 12, 12) == 1 => None,
            _ => match b(h, 6, 5) {
                0 => r_(0x20, rb, ra, 0, ra),
                1 => r_(0, rb, ra, 4, ra),
                2 => r_(0, rb, ra, 6, ra),
                _ => r_(0, rb, ra, 7, ra),
            },
        },
        (1, f @ (6 | 7)) => {
            let i = sx(
                b(h, 12, 12) << 8
                    | b(h, 6, 5) << 6
                    | b(h, 2, 2) << 5
                    | b(h, 11, 10) << 3
                    | b(h, 4, 3) << 1,
                9,
            );
            Some(
                b(i, 12, 12) << 31
                    | b(i, 10, 5) << 25
                    | ra << 15
                    | (f - 6) << 12
                    | b(i, 4, 1) << 8
                    | b(i, 11, 11) << 7
                    | 0x63,
            )
        }
        (2, 0) => i_(sh, rd, 1, rd, 0x13),
        (2, 2) => i_(
            b(h, 3, 2) << 6 | b(h, 12, 12) << 5 | b(h, 6, 4) << 2,
            2,
            2,
            rd,
            0x03,
        ),
        (2, 4) => match (b(h, 12, 12), rd, rs2) {
            (0, 1.., 0) => i_(0, rd, 0, 0, 0x67),
            (0, _, 1..) => r_(0, rs2, 0, 0, rd),
            (1, 1.., 0) => i_(0, rd, 0, 1, 0x67),
            (1, _, 1..) => r_(0, rs2, rd, 0, rd),
            _ => None,
        },
        (2, 6) => s_(b(h, 8, 7) << 6 | b(h, 12, 9) << 2, rs2, 2, 2),
        _ => None,
    }
}
