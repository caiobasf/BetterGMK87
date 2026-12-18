//! Tests the image with automatic rollback, without a keyboard.
//!
//! usage: simulador ORIGINAL_V0111.bin IMAGEM.bin
//!        simulador --atualizacao ORIGINAL_V0111.bin IMAGEM.bin
//!
//!        simulador --imagens IMAGEM.bin      (image upload only)
//!        simulador --ab V0111.bin IMAGEM.bin (A/B update only, generic rollback and saved settings)
//!        simulador --ajustes IMAGEM.bin      (saved settings only, time, macros and keys)
//!
//! `--atualizacao` uses the stock V0111 in the role of the firmware running on the keyboard and
//! flashes the image.
//!
//! Runs the image's real code, from the first byte until the hook finishes (only `sys_init`, which
//! touches the chip's clock, is skipped). In the power-cut tests, the "old" firmware is fake (with
//! whatever CRC32 is wanted); the real ones (V0105, V0111, v7) are read from `firmware/oficial` and
//! `firmware/projeto`, next to the V0111 passed in. From v8 on, any intact firmware in the other
//! bank works for the rollback.

mod ab;
mod ajustes;
mod atualiza;
mod confirma;
mod cpu;
mod flash;
mod imagem;
mod lateral;
mod luzes;
mod relogio;
mod tela;
mod video;

use cpu::{Cpu, Parada};
use flash::{sorteia, Fase, Flash};
use gravador::copia::{identifica, le_firmware, le_flash, PortaVia};

const CRC_V0105: u32 = 0x7A1B_C5FC;
const BANCO: usize = 0x4_0000;
const RESERVA: usize = 0x3_0000;
const CONFIRMA: usize = 0x3_1000;
const SYS_INIT: u32 = 0x548C;
const RELOGIO: u32 = 0x51B4;
/// Delay of N × 10 µs, used by the flash routines above.
const ESPERA: u32 = 0x1774;
const MARCA: usize = 0x20;

fn crc(d: &[u8], inicio: u32) -> u32 {
    d.iter().fold(inicio, |c, &x| {
        (0..8).fold(c ^ u32::from(x), |c, _| {
            c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// Fake firmware with the V0105's size and CRC32.
fn antigo_falso(tam: usize, semente: u64) -> Vec<u8> {
    antigo_falso_crc(tam, semente, CRC_V0105)
}

/// Fake firmware with a chosen size and CRC32.
fn antigo_falso_crc(tam: usize, semente: u64, alvo: u32) -> Vec<u8> {
    let mut s = semente;
    let mut d: Vec<u8> = (0..tam - 8).map(|_| sorteia(&mut s) as u8).collect();
    d[0x18..0x1C].copy_from_slice(&(tam as u32).to_le_bytes());
    d[0x20..0x24].copy_from_slice(b"KNLT");
    // 4 bytes that bring the CRC to the requested value (undoes 32 steps starting from it).
    let volta = (0..32).fold(alvo, |c, _| {
        if c >> 31 == 1 {
            (c ^ 0xEDB8_8320) << 1 | 1
        } else {
            c << 1
        }
    });
    let ajuste = crc(&d, u32::MAX) ^ volta;
    d.extend(ajuste.to_le_bytes());
    assert_eq!(crc(&d, u32::MAX), alvo);
    d.extend(alvo.to_le_bytes());
    d
}

/// The same image with a different CRC32: swaps the "GMK87-AB1" tag for "GMK87-AB2" (the code doesn't read it).
pub fn outra_versao(img: &[u8]) -> Vec<u8> {
    let mut d = img.to_vec();
    let p = d
        .windows(9)
        .position(|w| w == b"GMK87-AB1")
        .expect("imagem sem a marca da volta genérica");
    d[p + 8] = b'2';
    let n = d.len() - 4;
    let c = crc(&d[..n], u32::MAX);
    d[n..].copy_from_slice(&c.to_le_bytes());
    d
}

#[derive(Clone)]
struct Cenario {
    nova: Vec<u8>,
    antigo: Vec<u8>,
    /// Position of the new image.
    novo_em: usize,
    /// Bank the chip looks at first if both are active (unconfirmed: tests both).
    prefere: usize,
}

impl Cenario {
    fn antigo_em(&self) -> usize {
        BANCO - self.novo_em
    }

    /// State right after the update: new one active, old one with its marker zeroed.
    fn recem_atualizado(&self) -> Flash {
        let mut m = vec![0xFF; 0x10_0000];
        let mut s = 99;
        m[0x8_0000..].fill_with(|| sorteia(&mut s) as u8); // config: must not be touched
        m[self.novo_em..][..self.nova.len()].copy_from_slice(&self.nova);
        m[self.antigo_em()..][..self.antigo.len()].copy_from_slice(&self.antigo);
        m[self.antigo_em() + MARCA] = 0;
        let mut f = Flash::nova(m);
        f.permitido = self.permitido();
        f
    }

    pub(crate) fn permitido(&self) -> Vec<std::ops::Range<usize>> {
        let (n, a) = (self.novo_em, self.antigo_em());
        vec![
            n + RESERVA..n + RESERVA + 0x1000,
            n + CONFIRMA..n + CONFIRMA + 0x1000, // v8: only without an intact firmware in the other bank
            a..a + 0x1000,
            n + MARCA..n + MARCA + 1,
        ]
    }

    fn banco_de_boot(&self, f: &Flash) -> Option<usize> {
        [self.prefere, BANCO - self.prefere]
            .into_iter()
            .find(|&b| f.mem[b + MARCA] == 0x4B)
    }

    fn antigo_perfeito(&self, f: &Flash) -> bool {
        f.mem[self.antigo_em()..][..self.antigo.len()] == self.antigo
    }

    /// Powers the keyboard on once into the new image.
    fn liga(&self, f: Flash, corte: Option<(usize, Fase, u64)>) -> Result<(Flash, bool), String> {
        let estado = f.estado;
        let mut f = Flash::nova(f.mem);
        f.estado = estado;
        f.corte = corte;
        f.permitido = self.permitido();
        let mut cpu = Cpu::nova(&mut f, self.novo_em as u32);
        match cpu.roda(RELOGIO, &[SYS_INIT]) {
            Ok(_) => Ok((f, false)),
            Err(Parada::Corte) => Ok((f, true)),
            Err(Parada::Erro(e)) => Err(e),
        }
    }

    /// Returns `false` in the only undefended case: the erase of the old one's 1st sector stopped at
    /// the exact instant when the marker (which rises from 0x00 to 0xFF) was 0x4B, and the chip prefers that bank.
    /// After a cut: powering on again as many times as needed must end on the old one, intact.
    fn recupera(&self, mut f: Flash) -> Result<bool, String> {
        for _ in 0..3 {
            let b = self
                .banco_de_boot(&f)
                .ok_or("TECLADO MORTO: nenhum banco ativo")?;
            if b == self.antigo_em() {
                return match (self.antigo_perfeito(&f), f.meio_apagado) {
                    (true, _) => Ok(true),
                    (false, Some(a)) if a == b => Ok(false),
                    _ => Err("LIGOU NO ANTIGO CORROMPIDO".into()),
                };
            }
            f = self.liga(f, None)?.0;
        }
        Err("não voltou ao antigo".into())
    }
}

/// Sends a packet to the image's VIA handler, the way the 2.4G radio delivers it, and returns the response.
pub fn via(cpu: &mut Cpu, pedido: &[u8]) -> Result<Vec<u8>, Parada> {
    for i in 0..32 {
        cpu.grava8(0x9_2244 + i as u32, pedido.get(i).copied().unwrap_or(0))?;
    }
    cpu.grava8(0x8_0C0F, 1)?; // 2.4G mode
    cpu.grava8(0x8_0DC2, 1)?; // packet received
    cpu.pc = 0x2001_B88C;
    cpu.x[1] = 0x1_FFF0;
    let antes = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
    cpu.roda(0x1_FFF0, &[])?;
    let depois = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
    assert_eq!(antes, depois, "registradores salvos mudaram");
    assert_eq!(cpu.le8(0x8_0DC2)?, 2, "resposta não marcada para envio");
    (0..32).map(|i| cpu.le8(0x9_2244 + i)).collect()
}

struct PortaSimulada<'a, 'b>(&'a mut Cpu<'b>, Option<Vec<u8>>);

impl PortaVia for PortaSimulada<'_, '_> {
    fn envia(&mut self, p: &[u8; 32]) -> Result<(), String> {
        self.1 = Some(via(self.0, p).map_err(|e| format!("{e:?}"))?);
        Ok(())
    }
    fn recebe(&mut self, _: std::time::Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.1.take())
    }
}

/// The image reuses the last config saved by the V0105 and ignores whatever doesn't make sense.
fn config_antiga(cpu: &mut Cpu) -> Result<(), Parada> {
    const CONFIG: u32 = 0x8_0520;
    const CAMPOS: [usize; 18] = [
        1, 2, 3, 4, 5, 6, 7, 8, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46,
    ];
    let guardada = cpu.flash.mem[0x8_3000..0x8_4000].to_vec();
    let mut roda = |registros: &[[u8; 48]]| -> Result<Vec<u8>, Parada> {
        cpu.flash.mem[0x8_3000..0x8_4000].fill(0xFF);
        for (i, r) in registros.iter().enumerate() {
            cpu.flash.mem[0x8_3000 + 48 * i..][..48].copy_from_slice(r);
        }
        for i in 0..64 {
            cpu.grava8(CONFIG + i, if i == 49 { 11 } else { 0x77 })?;
        }
        cpu.pc = 0x2001_008C;
        cpu.x[1] = 0x1_FFF0;
        let antes = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
        cpu.roda(0x1_FFF0, &[ESPERA])?;
        assert_eq!(
            antes,
            (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec())
        );
        (0..64).map(|i| cpu.le8(CONFIG + i)).collect()
    };
    // Real record from the project keyboard (2026-12-16).
    let mut real = [0u8; 48];
    for (i, v) in [
        (1, 3),
        (3, 4),
        (8, 255),
        (9, 0x1D),
        (18, 3),
        (20, 255),
        (27, 255),
        (28, 2),
        (29, 9),
        (30, 2),
        (33, 1),
        (34, 8),
        (43, 0x64),
        (45, 1),
        (46, 9),
        (47, 0x1E),
    ] {
        real[i] = v;
    }
    let mut padrao = vec![0x77; 64];
    (padrao[27], padrao[49]) = (0xFF, 11);
    let mut certo = padrao.clone();
    CAMPOS.iter().for_each(|&i| certo[i] = real[i]);
    let outro = {
        let mut r = real;
        r[1] = 9;
        r[34] = 1;
        r
    };
    assert_eq!(roda(&[real])?, certo);
    assert_eq!(roda(&[outro, outro, real])?, certo, "não usou o último");
    assert_eq!(roda(&[real; 85])?, certo, "setor cheio");
    assert_eq!(roda(&[])?, padrao);
    for (i, v) in [
        (0, 1),
        (1, 19),
        (2, 10),
        (3, 200),
        (27, 1),
        (33, 3),
        (34, 0),
        (46, 0),
        (46, 83),
        (43, 59),
    ] {
        let mut ruim = real;
        ruim[i] = v;
        assert_eq!(roda(&[ruim])?, padrao, "aceitou byte {i} = {v}");
    }
    cpu.flash.mem[0x8_3000..0x8_4000].copy_from_slice(&guardada);
    println!("config do V0105: última aproveitada, 10 registros estranhos ignorados, fileira F em multimídia");
    Ok(())
}

/// Reads a region of flash through command 0x03.
fn le_via(cpu: &mut Cpu, endereco: u32, n: u8) -> Result<Vec<u8>, Parada> {
    let e = endereco.to_be_bytes();
    via(cpu, &[3, e[1], e[2], e[3], n])
}

/// Cuts power at each operation of the rollback and checks that the keyboard always ends up on the old one.
fn cortes(nova: &[u8], novo_em: usize, prefere: usize) -> Result<(), String> {
    let mut semente = 0x1234_5678_9ABC_DEF1 ^ (novo_em + prefere / 2) as u64;
    // A CRC that isn't the V0105's: since v8 the rollback accepts any intact firmware.
    let c = Cenario {
        nova: nova.to_vec(),
        antigo: antigo_falso_crc(0x2_1A34, 7 + novo_em as u64, 0x0BAD_C0DE),
        novo_em,
        prefere,
    };
    let (f, _) = c.liga(c.recem_atualizado(), None)?;
    assert!(c.antigo_perfeito(&f) && f.mem[novo_em + MARCA] == 0);
    // From here on, a small old firmware: the CRC dominates the runtime and the path is the same.
    let c = Cenario {
        antigo: antigo_falso_crc(0x3A34, 7 + novo_em as u64, 0x5EED_1234),
        ..c
    };
    // No cut.
    let (f, _) = c.liga(c.recem_atualizado(), None)?;
    let total = f.operacoes;
    assert!(c.antigo_perfeito(&f) && f.mem[novo_em + MARCA] == 0);
    assert_eq!(c.banco_de_boot(&f), Some(c.antigo_em()));
    assert!(f.mem[0x8_0000..] == c.recem_atualizado().mem[0x8_0000..]);
    // One cut at each point.
    let (mut casos, mut sem_defesa) = (0, 0);
    for op in 0..total {
        for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
            for _ in 0..if fase == Fase::Durante { 3 } else { 1 } {
                let s = sorteia(&mut semente);
                let (f, cortou) = c.liga(c.recem_atualizado(), Some((op, fase, s)))?;
                assert!(cortou);
                sem_defesa += usize::from(
                    !c.recupera(f)
                        .map_err(|e| format!("{e}: operação {op}, {fase:?}"))?,
                );
                casos += 1;
            }
        }
    }
    // Several consecutive cuts, at random.
    for caso in 0..100 {
        let mut f = c.recem_atualizado();
        for _ in 0..4 {
            if c.banco_de_boot(&f) != Some(novo_em) {
                break;
            }
            let op = sorteia(&mut semente) as usize % total;
            let fase =
                [Fase::Antes, Fase::Durante, Fase::Depois][sorteia(&mut semente) as usize % 3];
            f = c.liga(f, Some((op, fase, sorteia(&mut semente))))?.0;
        }
        sem_defesa += usize::from(
            !c.recupera(f)
                .map_err(|e| format!("{e}: cortes seguidos, caso {caso}"))?,
        );
    }
    println!("nova em {novo_em:#x}, chip prefere {prefere:#x}: {total} operações, {casos} cortes únicos e 100 sequências; sem defesa (marca lida 0x4B no meio do apagamento): {sem_defesa}");
    Ok(())
}

fn main() -> Result<(), String> {
    let arg = |i| {
        std::env::args()
            .nth(i)
            .ok_or("uso: simulador V0111.bin IMAGEM.bin")
    };
    if arg(1)? == "--luzes" {
        let nova = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let c = Cenario {
            antigo: antigo_falso(0x3A34, 5),
            novo_em: BANCO,
            nova,
            prefere: 0,
        };
        let mut f = c.recem_atualizado();
        let mut cpu = Cpu::nova(&mut f, BANCO as u32);
        cpu.roda(RELOGIO, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        let n = |i| arg(i)?.parse::<u8>().map_err(|e| e.to_string());
        return luzes::explora(&mut cpu, &arg(3)?, n(4)?, n(5)?, n(6)?);
    }
    if arg(1)? == "--relogio" {
        let nova = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let sistema = std::fs::read(arg(3)?).map_err(|e| e.to_string())?;
        let c = Cenario {
            antigo: antigo_falso(0x3A34, 5),
            novo_em: BANCO,
            nova,
            prefere: 0,
        };
        let mut f = c.recem_atualizado();
        let mut cpu = Cpu::nova(&mut f, BANCO as u32);
        cpu.roda(RELOGIO, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        relogio::mapa(&mut cpu, &sistema)?;
        return relogio::guarda(&mut cpu, &sistema, std::env::args().any(|a| a == "--v7"));
    }
    if arg(1)? == "--lateral" {
        let nova = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let c = Cenario {
            antigo: antigo_falso(0x3A34, 5),
            novo_em: BANCO,
            nova,
            prefere: 0,
        };
        let mut f = c.recem_atualizado();
        let mut cpu = Cpu::nova(&mut f, BANCO as u32);
        cpu.roda(RELOGIO, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        lateral::explora(&mut cpu)?;
        return if std::env::args().any(|a| a == "--v7") {
            lateral::testa(&mut cpu)
        } else {
            Ok(())
        };
    }
    if arg(1)? == "--imagens" {
        let nova = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let c = Cenario {
            antigo: antigo_falso(0x3A34, 5),
            novo_em: BANCO,
            nova,
            prefere: 0,
        };
        let mut f = c.recem_atualizado();
        let mut cpu = Cpu::nova(&mut f, BANCO as u32);
        cpu.roda(RELOGIO, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        imagem::testa(&mut cpu)?;
        lateral::testa(&mut cpu)?;
        return video::testa(&mut cpu);
    }
    if arg(1)? == "--ajustes" {
        let nova = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        return ajustes::testa(&nova);
    }
    if arg(1)? == "--ab" {
        let original = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
        let nova = std::fs::read(arg(3)?).map_err(|e| e.to_string())?;
        ab::tudo(&arg(2)?, &original, &nova)?;
        return ajustes::testa(&nova);
    }
    if arg(1)? == "--atualizacao" {
        let le = |i| std::fs::read(arg(i)?).map_err(|e| e.to_string());
        let (antigo, nova) = (le(2)?, le(3)?);
        return std::thread::scope(|t| {
            [0, BANCO]
                .map(|b| {
                    t.spawn({
                        let (a, n) = (&antigo, &nova);
                        move || atualiza::testa(a, n, b)
                    })
                })
                .into_iter()
                .try_for_each(|h| h.join().map_err(|_| "teste falhou".to_string())?)
        });
    }
    let original = std::fs::read(arg(1)?).map_err(|e| e.to_string())?;
    let nova = std::fs::read(arg(2)?).map_err(|e| e.to_string())?;
    std::thread::scope(|t| {
        let testes: Vec<_> = [(0, 0), (0, BANCO), (BANCO, 0), (BANCO, BANCO)]
            .into_iter()
            .map(|(novo_em, prefere)| {
                t.spawn({
                    let nova = &nova;
                    move || {
                        cortes(nova, novo_em, prefere)?;
                        confirma::testa(nova, novo_em, prefere)
                    }
                })
            })
            .collect();
        testes
            .into_iter()
            .try_for_each(|h| h.join().map_err(|_| "teste falhou".to_string())?)
    })?;

    confirma::sem_antigo(&nova)?;
    ab::tudo(&arg(1)?, &original, &nova)?;
    ajustes::testa(&nova)?;
    // Flash locked, as the firmware leaves it after boot.
    for estado in [[0x30, 0], [0x7C, 0x42], [0, 0x40]] {
        let c = Cenario {
            nova: nova.clone(),
            antigo: antigo_falso(0x3A34, 3),
            novo_em: BANCO,
            prefere: 0,
        };
        let mut f = c.recem_atualizado();
        f.estado = estado;
        let (f, _) = c.liga(f, None)?;
        assert!(
            c.antigo_perfeito(&f) && f.mem[BANCO + MARCA] == 0,
            "travada: {estado:x?}"
        );
        assert_eq!(f.estado, [0, estado[1] & 0x3F]);
    }
    println!("flash travada: destrava e volta");


    // Copy the entire old firmware through VIA, after the rollback.
    let c = Cenario {
        antigo: antigo_falso(0x2_1A34, 5),
        novo_em: BANCO,
        nova,
        prefere: 0,
    };
    let mut f = c.recem_atualizado();
    let mut cpu = Cpu::nova(&mut f, BANCO as u32);
    let texto = |p| match p {
        Parada::Corte => "corte".to_string(),
        Parada::Erro(e) => e,
    };
    cpu.roda(RELOGIO, &[SYS_INIT]).map_err(texto)?;
    // After the hook, no firmware routine may change the chip's flash.
    let antes = (cpu.flash.mem.clone(), cpu.flash.operacoes);
    for (rotina, args) in [
        (0x2000_AD44, [0x8_3000, 0, 0]),         // erase sector
        (0x2000_ACE0, [0x8_3000, 64, 0x8_0520]), // write page
        (0x2000_F938, [0x8_2000, 64, 0x8_0560]), // write config
        (0x2000_FF6C, [0x40, 0x8_3000, 0x40]),   // append record
        (0x2001_008C, [0, 0, 0]),                // load config / restore defaults
    ] {
        cpu.x[10..13].copy_from_slice(&args);
        cpu.x[13] = 0x8_0520;
        cpu.x[1] = 0x1_FFF0;
        cpu.pc = rotina;
        cpu.roda(0x1_FFF0, &[ESPERA]).map_err(texto)?;
    }
    assert!((&cpu.flash.mem, cpu.flash.operacoes) == (&antes.0, antes.1));
    println!("rotinas de gravação do firmware: bloqueadas, config intacta");
    // Keys after the config routine: defaults with the VIA protocol codes in use.
    let tecla = |cpu: &mut Cpu, base: u32, i: u32| -> Result<[u8; 2], Parada> {
        Ok([cpu.le8(base + 2 * i)?, cpu.le8(base + 2 * i + 1)?])
    };
    for (protocolo, fn_, luz) in [
        (9, [0x51, 0x01], [0x5C, 0xCC]),
        (11, [0x52, 0x21], [0x78, 0x2A]),
    ] {
        cpu.grava8(0x8_0551, protocolo).map_err(texto)?;
        cpu.pc = 0x2001_008C;
        cpu.x[1] = 0x1_FFF0;
        let antes = (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec());
        cpu.roda(0x1_FFF0, &[ESPERA]).map_err(texto)?;
        assert_eq!(
            antes,
            (cpu.x[2], cpu.x[8], cpu.x[9], cpu.x[18..28].to_vec())
        );
        let (camada0, camada1) = (0x8_0800 - 196, 0x8_0800 + 44);
        assert_eq!(
            tecla(&mut cpu, camada0, 85).map_err(texto)?,
            fn_,
            "tecla Fn"
        );
        assert_eq!(
            tecla(&mut cpu, camada1, 26).map_err(texto)?,
            luz,
            "atalho de luz"
        );
        assert_eq!(
            tecla(&mut cpu, camada0, 0).map_err(texto)?,
            [0, 0x29],
            "Esc"
        );
    }
    assert!((&cpu.flash.mem, cpu.flash.operacoes) == (&antes.0, antes.1));
    println!("tecla Fn e atalhos: códigos certos nos dois protocolos, sem gravar");
    config_antiga(&mut cpu).map_err(texto)?;
    tela::testa(&mut cpu).map_err(texto)?;
    imagem::testa(&mut cpu)?;
    lateral::testa(&mut cpu)?;
    video::testa(&mut cpu)?;
    // The real copy program, through the same handler.
    let mut porta = PortaSimulada(&mut cpu, None);
    assert_eq!(identifica(&mut porta)?, 9);
    let (copia, crc) = le_firmware(&mut porta, 0, |_| {})?;
    assert!(copia == c.antigo && crc == CRC_V0105, "cópia diferente");
    assert!(le_firmware(&mut porta, 0x8_0000, |_| {}).is_err());
    // The last bytes and the address's 64 KB rollover.
    for a in [0xF_F000, 0xFFF0] {
        assert!(
            le_flash(&mut porta, a, 0x1000.min(0x10_0000 - a), |_| {})?
                == porta.0.flash.mem[a..a + 0x1000.min(0x10_0000 - a)]
        );
    }
    for (a, n) in [(0, 0), (0, 28), (0, 255), (0xF_FFF0, 17), (0xFF_FFFF, 1)] {
        let r = le_via(&mut cpu, a, n).map_err(texto)?;
        assert_eq!((r[0], r[2]), (1, 9), "pedido inválido aceito: {a:#x}, {n}");
    }
    println!(
        "cópia pelo VIA: {} bytes idênticos; pedidos inválidos recusados",
        copia.len()
    );
    Ok(())
}
