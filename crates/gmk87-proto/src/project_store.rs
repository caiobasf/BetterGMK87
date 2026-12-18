//! Pedidos da v8 do firmware do projeto (`firmware/README.md`, "Versão 8"): ajustes salvos no
//! teclado, hora sem fio e estado dos bancos de firmware. Pelo cabo ou pelo 2.4G.
//!
//! Byte 4 da resposta: `0` feito, `1` recusado, `3` gravou mas não conferiu.

use chrono::NaiveDateTime;

use crate::config::{Config, CONFIG_LEN};
use crate::error::{Error, Result};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, VIA_PACKET};

const SAVE: u8 = 0x23;
const SAVED: u8 = 0x24;
const ERASE: u8 = 0x25;
const TIME: u8 = 0x26;
const BANKS: u8 = 0x27;
const BATTERY: u8 = 0x28;

/// Recursos da v8, no byte 12 da resposta ao `04 00`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Features2(pub u8);

impl Features2 {
    /// Volta para qualquer firmware íntegro no outro banco (atualizar sem o V0105).
    pub fn ab(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn save(self) -> bool {
        self.0 & 2 != 0
    }
    pub fn time(self) -> bool {
        self.0 & 4 != 0
    }
    /// Macros e camadas lidas e gravadas na RAM (e salvas com os ajustes).
    pub fn macros(self) -> bool {
        self.0 & 8 != 0
    }
    pub fn banks(self) -> bool {
        self.0 & 16 != 0
    }
    /// Nível e carga da bateria (v9, `04 28`).
    pub fn battery(self) -> bool {
        self.0 & 32 != 0
    }
}

/// Bateria como o firmware a vê: as mesmas variáveis que ele usa para desenhar o ícone na tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// 0 a 100.
    pub percent: u8,
    pub charge: Charge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Discharging,
    Charging,
    Full,
}

fn request(port: &mut impl ViaPort, args: &[u8]) -> Result<[u8; VIA_PACKET]> {
    let mut p = [0u8; VIA_PACKET];
    p[..args.len()].copy_from_slice(args);
    let r = exchange(port, &p, 2)?;
    match r[4] {
        0 => Ok(r),
        3 => Err(Error::Checksum(
            "o teclado gravou, mas a conferência falhou".into(),
        )),
        s => Err(Error::InvalidValue(format!(
            "o teclado recusou o pedido 0x{:02x} ({s})",
            args[1]
        ))),
    }
}

/// Resultado de salvar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub sequence: u32,
    /// Já estava salvo igual: nada foi gravado.
    pub unchanged: bool,
}

/// Grava no teclado os ajustes que estão na RAM (config, cor por tecla, camadas e macros).
pub fn save(port: &mut impl ViaPort) -> Result<Saved> {
    let r = request(port, &[COMMAND, SAVE, b'S', b'A', b'V'])?;
    Ok(Saved {
        sequence: u32::from_le_bytes([r[5], r[6], r[7], r[8]]),
        unchanged: r[9] == 1,
    })
}

/// O que está salvo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedState {
    /// `None` se não há nada salvo.
    pub sector: Option<u8>,
    pub sequence: u32,
    /// A RAM do teclado é igual ao salvo.
    pub matches: bool,
}

pub fn saved_state(port: &mut impl ViaPort) -> Result<SavedState> {
    let r = request(port, &[COMMAND, SAVED])?;
    Ok(SavedState {
        sector: (r[5] != 0).then_some(r[5]),
        sequence: u32::from_le_bytes([r[6], r[7], r[8], r[9]]),
        matches: r[13] == 1,
    })
}

/// Apaga o que está salvo; ao religar, valem os padrões de antes.
pub fn erase_saved(port: &mut impl ViaPort) -> Result<()> {
    request(port, &[COMMAND, ERASE, b'A', b'P', b'G']).map(|_| ())
}

/// Acerta o relógio do teclado (cabo ou 2.4G).
pub fn set_time(port: &mut impl ViaPort, now: &NaiveDateTime) -> Result<()> {
    let mut c = Config::from_bytes([0; CONFIG_LEN]);
    c.set_datetime(now);
    let t = c.datetime_raw();
    let mut args = vec![COMMAND, TIME];
    args.extend_from_slice(&t);
    request(port, &args).map(|_| ())
}

/// Estado dos dois bancos de firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Banks {
    /// Esta imagem é a ativa.
    pub active: bool,
    /// Esta imagem já foi confirmada (fica ao religar).
    pub confirmed: bool,
    /// Há um firmware íntegro no outro banco (para onde a volta iria).
    pub other_valid: bool,
    pub other_active: bool,
    /// Banco desta imagem: `0` ou `0x40000`.
    pub bank: usize,
    pub crc: u32,
    /// `None` se o outro banco não tem firmware íntegro.
    pub other_crc: Option<u32>,
}

impl Banks {
    /// Dá para gravar outro firmware agora: esta imagem é a ativa e já foi confirmada (ou não há
    /// nada no outro banco a proteger). Uma imagem em teste diria "deu certo" sem gravar.
    pub fn can_update(&self) -> bool {
        self.active && (self.confirmed || !self.other_valid)
    }

    /// Imagem nova em teste: ela mesma reativou a anterior, que volta ao desligar; esperando
    /// confirmar.
    pub fn testing(&self) -> bool {
        !self.active && self.other_active && self.other_valid
    }
}

pub fn banks(port: &mut impl ViaPort) -> Result<Banks> {
    let mut p = [0u8; VIA_PACKET];
    p[..2].copy_from_slice(&[COMMAND, BANKS]);
    let r = exchange(port, &p, 2)?;
    let word = |i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
    let other = word(11);
    Ok(Banks {
        active: r[5] & 1 != 0,
        confirmed: r[5] & 2 != 0,
        other_valid: r[5] & 4 != 0,
        other_active: r[5] & 8 != 0,
        bank: usize::from(r[6]) << 16,
        crc: word(7),
        other_crc: (r[5] & 4 != 0).then_some(other),
    })
}

/// Lê a bateria (v9). Só lê.
pub fn battery(port: &mut impl ViaPort) -> Result<Battery> {
    let r = request(port, &[COMMAND, BATTERY])?;
    let charge = match r[6] {
        1 => Charge::Charging,
        2 => Charge::Full,
        _ => Charge::Discharging,
    };
    Ok(Battery {
        percent: r[5].min(100),
        charge,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct One(Vec<u8>, Vec<[u8; VIA_PACKET]>);

    impl ViaPort for One {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            self.1.push(*p);
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            let mut r = self.0.clone();
            r.resize(VIA_PACKET, 0);
            Ok(Some(r))
        }
    }

    #[test]
    fn bank_states_after_install_and_confirm() {
        // Depois de gravar e antes de confirmar: 0C; confirmada: 07 (firmware/README.md).
        let reply = |s: u8| {
            let mut r = vec![4, 0x27, 0, 0, 0, s, 4];
            r.extend(0x2EE7_8D02u32.to_le_bytes());
            r.extend(0x7A1B_C5FCu32.to_le_bytes());
            r
        };
        let b = banks(&mut One(reply(0x07), Vec::new())).unwrap();
        assert!(b.can_update() && !b.testing());
        assert_eq!(
            (b.bank, b.crc, b.other_crc),
            (0x4_0000, 0x2EE7_8D02, Some(0x7A1B_C5FC))
        );
        // 0C: em teste, a anterior está ativa e volta ao desligar.
        let b = banks(&mut One(reply(0x0C), Vec::new())).unwrap();
        assert!(b.testing() && !b.can_update());
    }

    #[test]
    fn battery_reads_level_and_charge() {
        let mut port = One(vec![4, 0x28, 0, 0, 0, 87, 1], Vec::new());
        let b = battery(&mut port).unwrap();
        assert_eq!(
            b,
            Battery {
                percent: 87,
                charge: Charge::Charging
            }
        );
        assert_eq!(port.1[0][..2], [4, 0x28]);
        // Valor fora da faixa não passa de 100.
        let b = battery(&mut One(vec![4, 0x28, 0, 0, 0, 200, 2], Vec::new())).unwrap();
        assert_eq!(
            b,
            Battery {
                percent: 100,
                charge: Charge::Full
            }
        );
    }

    #[test]
    fn time_goes_in_bcd_with_sunday_zero() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 20)
            .unwrap()
            .and_hms_opt(21, 47, 5)
            .unwrap();
        let mut port = One(vec![4, 0x26, 0, 0, 0], Vec::new());
        set_time(&mut port, &now).unwrap();
        assert_eq!(
            &port.1[0][..9],
            &[4, 0x26, 0x05, 0x47, 0x21, 0, 0x20, 0x12, 0x26]
        );
        let mut refused = One(vec![4, 0x26, 0, 0, 1], Vec::new());
        assert!(set_time(&mut refused, &now).is_err());
    }

    #[test]
    fn save_reports_unchanged_and_unverified() {
        let ok = vec![4, 0x23, 0, 0, 0, 9, 0, 0, 0, 1];
        let s = save(&mut One(ok, Vec::new())).unwrap();
        assert_eq!((s.sequence, s.unchanged), (9, true));
        let bad = vec![4, 0x23, 0, 0, 3];
        assert!(matches!(
            save(&mut One(bad, Vec::new())),
            Err(Error::Checksum(_))
        ));
    }
}

/// Macros: 16, num buffer de 512 bytes, separadas por `0`. Texto comum vai como ASCII; as ações
/// (apertar, soltar, esperar) começam com `1` e são guardadas como estão.
pub mod macros {
    use super::*;

    pub const COUNT: usize = 16;
    pub const BUFFER: usize = 512;
    const WRITE: u8 = 0x0F;
    const PIECE: usize = 28;

    /// Um pedaço de uma macro.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Part {
        Text(String),
        /// Ação do VIA, crua (começa com `1`).
        Action(Vec<u8>),
    }

    /// Separa o buffer em macros (sempre [`COUNT`], vazias no fim).
    pub fn decode(buffer: &[u8]) -> Vec<Vec<Part>> {
        let mut out = Vec::new();
        let mut cur: Vec<Part> = Vec::new();
        let mut i = 0;
        while i < buffer.len() && out.len() < COUNT {
            match buffer[i] {
                0 => {
                    out.push(std::mem::take(&mut cur));
                    i += 1;
                }
                1 => {
                    // Prefixo, código da ação e o resto: 1 byte de tecla (1–3), 2 bytes (5–7) ou
                    // números até '|' (4, esperar).
                    let code = buffer.get(i + 1).copied().unwrap_or(0);
                    let len = match code {
                        1..=3 => 3,
                        5..=7 => 4,
                        4 => buffer[i..]
                            .iter()
                            .position(|&b| b == b'|' || b == 0)
                            .map_or(buffer.len() - i, |p| p + 1),
                        _ => 2,
                    }
                    .min(buffer.len() - i);
                    cur.push(Part::Action(buffer[i..i + len].to_vec()));
                    i += len;
                }
                b => {
                    let c = char::from(b);
                    match cur.last_mut() {
                        Some(Part::Text(t)) => t.push(c),
                        _ => cur.push(Part::Text(c.to_string())),
                    }
                    i += 1;
                }
            }
        }
        out.resize(COUNT, Vec::new());
        out
    }

    /// Junta as macros num buffer. Só ASCII visível, Enter e Tab no texto.
    pub fn encode(macros: &[Vec<Part>]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for m in macros.iter().take(COUNT) {
            for part in m {
                match part {
                    Part::Text(t) => {
                        for c in t.chars() {
                            if !(c.is_ascii_graphic() || c == ' ' || c == '\n' || c == '\t') {
                                return Err(Error::InvalidValue(format!(
                                    "a macro só aceita letras sem acento e sinais do teclado (\"{c}\")"
                                )));
                            }
                            out.push(c as u8);
                        }
                    }
                    Part::Action(a) => out.extend_from_slice(a),
                }
            }
            out.push(0);
        }
        if out.len() > BUFFER {
            return Err(Error::InvalidValue(format!(
                "as macros passam de {BUFFER} bytes ({})",
                out.len()
            )));
        }
        out.resize(BUFFER, 0);
        Ok(out)
    }

    /// Grava o buffer de macros na RAM do teclado (v8, VIA `0x0F`). Para salvar de vez, [`save`].
    pub fn write(port: &mut impl ViaPort, buffer: &[u8]) -> Result<()> {
        if buffer.len() > BUFFER {
            return Err(Error::InvalidValue("buffer de macros grande demais".into()));
        }
        for (k, chunk) in buffer.chunks(PIECE).enumerate() {
            let [hi, lo] = ((k * PIECE) as u16).to_be_bytes();
            let mut p = [0u8; VIA_PACKET];
            p[..4].copy_from_slice(&[WRITE, hi, lo, chunk.len() as u8]);
            p[4..4 + chunk.len()].copy_from_slice(chunk);
            exchange(port, &p, 4)?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn text_and_actions_round_trip() {
            let mut buf = b"ola\n".to_vec();
            buf.push(0);
            buf.extend_from_slice(&[1, 2, 0xE0, b'c', 1, 3, 0xE0, 0]);
            buf.extend_from_slice(&[1, 4, b'1', b'0', b'0', b'|', b'x', 0]);
            buf.resize(BUFFER, 0);
            let m = decode(&buf);
            assert_eq!(m.len(), COUNT);
            assert_eq!(m[0], vec![Part::Text("ola\n".into())]);
            assert_eq!(m[1][0], Part::Action(vec![1, 2, 0xE0]));
            assert_eq!(m[1][1], Part::Text("c".into()));
            assert_eq!(m[2][0], Part::Action(b"\x01\x04100|".to_vec()));
            assert_eq!(encode(&m).unwrap(), buf);
            assert!(encode(&[vec![Part::Text("ç".into())]]).is_err());
            assert!(encode(&[vec![Part::Text("a".repeat(600))]]).is_err());
        }
    }
}
