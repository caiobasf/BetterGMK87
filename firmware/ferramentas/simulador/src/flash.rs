//! NOR flash memory behind the chip's registers: programming only takes bits from 1 to 0, erasing
//! sets 4 KB to 0xFF, and power can be lost before, during or after each operation.

pub struct Corte;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fase {
    Antes,
    Durante,
    Depois,
}

pub struct Flash {
    pub mem: Vec<u8>,
    /// (operation number, phase, corruption seed)
    pub corte: Option<(usize, Fase, u64)>,
    pub operacoes: usize,
    /// Ranges where erasing or writing is allowed; anything else is a fatal error.
    pub permitido: Vec<std::ops::Range<usize>>,
    /// Sector whose erase was interrupted.
    pub meio_apagado: Option<usize>,
    /// Status registers 1 and 2. With BP or CMP set, the lower 512 KB don't change.
    pub estado: [u8; 2],
    controle: u8,
    enviados: Vec<u8>,
    resposta: u8,
    lidos: usize,
    pode_gravar: bool,
    ocupada: u8,
}

pub fn sorteia(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

impl Flash {
    pub fn nova(mem: Vec<u8>) -> Self {
        Flash {
            mem,
            corte: None,
            operacoes: 0,
            permitido: Vec::new(),
            meio_apagado: None,
            estado: [0; 2],
            controle: 0x10,
            enviados: Vec::new(),
            resposta: 0,
            lidos: 0,
            pode_gravar: false,
            ocupada: 0,
        }
    }

    pub fn selecionada(&self) -> bool {
        self.controle & 0x10 == 0
    }

    fn endereco(&self) -> usize {
        self.enviados[1..4]
            .iter()
            .fold(0, |a, &x| a << 8 | usize::from(x))
    }

    /// One byte exchanged with the flash in the read direction.
    fn recebe(&mut self) {
        self.resposta = match self.enviados[0] {
            0x05 => {
                let o = self.estado[0] | u8::from(self.ocupada > 0);
                self.ocupada = self.ocupada.saturating_sub(1);
                o
            }
            0x3B => {
                assert_eq!(self.enviados.len(), 5, "leitura sem o byte de espera");
                let v = self.mem[(self.endereco() + self.lidos) % self.mem.len()];
                self.lidos += 1;
                v
            }
            0x35 => self.estado[1],
            0x9F => {
                self.lidos += 1;
                [0x85, 0x60, 0x14][(self.lidos - 1) % 3]
            }
            c => panic!("leitura depois do comando {c:#x}"),
        };
    }

    pub fn le_reg(&mut self, r: u32) -> u8 {
        match r {
            0 => {
                let v = self.resposta;
                if self.controle & 1 != 0 {
                    self.recebe();
                }
                v
            }
            1 => self.controle,
            _ => 0, // never busy
        }
    }

    pub fn grava_reg(&mut self, r: u32, v: u8) -> Result<(), Corte> {
        match r {
            0 => {
                if !self.selecionada() {
                    self.controle &= !0x10;
                    self.enviados.clear();
                }
                if self.controle & 2 != 0 || self.enviados.first() == Some(&0x05) {
                    self.recebe();
                } else {
                    self.enviados.push(v);
                }
            }
            1 => {
                let antes = self.selecionada();
                self.controle = v;
                if antes && !self.selecionada() {
                    let r = self.executa();
                    self.enviados.clear();
                    self.lidos = 0;
                    return r;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The chip executes the command when it is deselected.
    fn executa(&mut self) -> Result<(), Corte> {
        let Some(&cmd) = self.enviados.first() else {
            return Ok(());
        };
        assert!(self.ocupada == 0, "comando {cmd:#x} com a flash ocupada");
        let (ini, novo) = match cmd {
            0x06 => {
                self.pode_gravar = true;
                return Ok(());
            }
            0x05 | 0x35 | 0x9F | 0x3B => return Ok(()),
            0x01 => {
                assert!(self.pode_gravar && self.enviados.len() == 3);
                self.pode_gravar = false;
                self.estado = [self.enviados[1], self.enviados[2]];
                self.ocupada = 3;
                return Ok(());
            }
            0x20 => {
                assert_eq!(self.enviados.len(), 4);
                (self.endereco() & !0xFFF, vec![0xFF; 4096])
            }
            0x02 => {
                let (a, d) = (self.endereco(), &self.enviados[4..]);
                assert!(!d.is_empty() && a % 256 + d.len() <= 256, "cruza página");
                let novo = d.iter().zip(&self.mem[a..]).map(|(x, y)| x & y).collect();
                (a, novo)
            }
            c => panic!("comando de flash inesperado: {c:#x}"),
        };
        assert!(self.pode_gravar, "gravação sem 0x06 antes");
        self.pode_gravar = false;
        let fim = ini + novo.len();
        assert!(
            self.permitido
                .iter()
                .any(|p| p.start <= ini && fim <= p.end),
            "operação {cmd:#x} fora do permitido: {ini:#x}..{fim:#x}"
        );
        if (self.estado[0] & 0x7C != 0 || self.estado[1] & 0x40 != 0) && ini < 0x8_0000 {
            self.ocupada = 3;
            return Ok(()); // locked: the chip ignores it, without notice
        }
        let n = self.operacoes;
        self.operacoes += 1;
        let corte = self.corte.filter(|c| c.0 == n);
        match corte {
            Some((_, Fase::Antes, _)) => return Err(Corte),
            Some((_, Fase::Durante, mut s)) => {
                self.meio_apagado = (cmd == 0x20).then_some(ini);
                // Each bit that was going to change either changes or doesn't, at random.
                for (m, v) in self.mem[ini..fim].iter_mut().zip(&novo) {
                    *m ^= (*m ^ v) & sorteia(&mut s) as u8;
                }
                return Err(Corte);
            }
            _ => {}
        }
        self.mem[ini..fim].copy_from_slice(&novo);
        self.ocupada = 3;
        if corte.is_some() {
            return Err(Corte);
        }
        Ok(())
    }
}
