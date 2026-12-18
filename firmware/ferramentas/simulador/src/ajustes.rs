//! v9: battery (`04 28`).
//! v8: settings saved in the chip's flash (`04 23` save, `04 24` state, `04 25` erase), applied at
//! power-up; time on the clock (`04 26`); macros and keys read and written in RAM (VIA 0x0E, 0x0F,
//! 0x10, 0x12).

use crate::confirma::CONFIRMAR;
use crate::cpu::{Cpu, Parada};
use crate::flash::{sorteia, Fase, Flash};
use crate::{antigo_falso, crc, via, Cenario, BANCO, ESPERA, RELOGIO, SYS_INIT};

const SALVO: [usize; 2] = [0xC_0000, 0xC_1000];
const CONFIG: u32 = 0x8_0520;
/// (RAM address, size), in record order.
const TRECHOS: [(u32, usize); 4] = [(CONFIG, 64), (0x8_05AC, 384), (0x8_073C, 960), (0x8_0E94, 512)];
const DADOS: usize = 1920;
const RTC: u32 = 0x2001_1CB8;
/// Config fields that are restored at power-up, if valid.
const VOLTAM: [usize; 19] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46];
const BRANCO: usize = 47;

fn texto(p: Parada) -> String {
    match p {
        Parada::Corte => "corte".into(),
        Parada::Erro(e) => e,
    }
}

/// What gets saved, read from RAM.
fn ram(cpu: &mut Cpu) -> Result<Vec<u8>, Parada> {
    let mut v = Vec::new();
    for (a, n) in TRECHOS {
        for i in 0..n as u32 {
            v.push(cpu.le8(a + i)?);
        }
    }
    Ok(v)
}

fn grava_ram(cpu: &mut Cpu, a: u32, d: &[u8]) -> Result<(), Parada> {
    d.iter()
        .enumerate()
        .try_for_each(|(i, &b)| cpu.grava8(a + i as u32, b))
}

/// RAM config before the config routine: a recognizable pattern, VIA protocol 11.
fn config_padrao() -> Vec<u8> {
    (0..64).map(|i| if i == 49 { 11 } else { 0x77 }).collect()
}

/// Boots the (confirmed) image and runs the config routine, which the firmware calls after the hook.
fn liga(f: &mut Flash) -> Result<Cpu<'_>, Parada> {
    let mut cpu = Cpu::nova(f, BANCO as u32);
    cpu.roda(RELOGIO, &[SYS_INIT])?;
    cpu.solto = true; // chip clock, which image upload and the lights read
    grava_ram(&mut cpu, CONFIG, &config_padrao())?;
    cpu.pc = 0x2001_008C;
    cpu.x[1] = 0x1_FFF0;
    cpu.roda(0x1_FFF0, &[ESPERA])?;
    Ok(cpu)
}

/// Record as the firmware writes it: 16-byte header followed by the data.
fn registro(seq: u32, dados: &[u8]) -> Vec<u8> {
    let mut r = b"G87S".to_vec();
    r.extend([1, 0, 0x80, 7]);
    r.extend(seq.to_le_bytes());
    let c = crc(dados, crc(&r[4..12], u32::MAX));
    r.extend(c.to_le_bytes());
    r.extend(dados);
    r
}

/// VIA request that may call the chip clock routine (I2C, which the simulator lacks): the call
/// is recorded with the config's time at that instant, and returns without doing anything.
fn via_rtc(cpu: &mut Cpu, pedido: &[u8]) -> Result<(Vec<u8>, Vec<[u8; 7]>), Parada> {
    for i in 0..32 {
        cpu.grava8(0x9_2244 + i as u32, pedido.get(i).copied().unwrap_or(0))?;
    }
    cpu.grava8(0x8_0C0F, 1)?; // the handler is the same on the cable and on 2.4G
    cpu.grava8(0x8_0DC2, 1)?;
    cpu.pc = 0x2001_B88C;
    cpu.x[1] = 0x1_FFF0;
    let mut chamadas = Vec::new();
    while cpu.roda_ate(&[0x1_FFF0, RTC], &[])? != 0x1_FFF0 {
        let mut h = [0; 7];
        for (i, v) in h.iter_mut().enumerate() {
            *v = cpu.le8(CONFIG + 35 + i as u32)?;
        }
        chamadas.push(h);
        cpu.pc = cpu.x[1];
    }
    assert_eq!(cpu.le8(0x8_0DC2)?, 2, "resposta não marcada para envio");
    Ok(((0..32).map(|i| cpu.le8(0x9_2244 + i)).collect::<Result<_, _>>()?, chamadas))
}

fn seq(r: &[u8], de: usize) -> u32 {
    u32::from_le_bytes(r[de..de + 4].try_into().unwrap())
}

/// Changes everything that gets saved, through the commands (and some config bytes directly in RAM).
fn muda_tudo(cpu: &mut Cpu, s: &mut u64) -> Result<(), String> {
    let p = |cpu: &mut Cpu, q: &[u8]| via(cpu, q).map_err(texto);
    // Lights (per-key color), side LED, key colors, screen.
    assert_eq!(p(cpu, &[4, 0x1D, 0, 0, 0, 0x55, 7, 2, 1, 33, 9])?[4], 0);
    assert_eq!(p(cpu, &[4, 0x1F, 0, 0, 0, 2, 5, 1, 4])?[4], 0);
    for led in (0..85).step_by(9) {
        let mut q = vec![4, 0x1C, led, 9.min(85 - led), 0];
        q.extend((0..27).map(|_| sorteia(s) as u8));
        assert_eq!(p(cpu, &q)?[4], 0);
    }
    assert_eq!(p(cpu, &[4, 1, 2, 5, 7, 120, 0])?[2], 0);
    // Keys: one per layer, through VIA 0x05 (layer, row, column, code).
    for camada in 0..4u8 {
        let pos = 10 + 13 * camada;
        p(cpu, &[5, camada, pos / 15, pos % 15, 0x40 + camada, sorteia(s) as u8])?;
    }
    // Macros: 512 bytes through 0x0F, 28 at a time.
    for pos in (0..512u16).step_by(28) {
        let n = 28.min(512 - pos) as u8;
        let mut q = vec![0x0F, (pos >> 8) as u8, pos as u8, n];
        q.extend((0..n).map(|_| sorteia(s) as u8));
        p(cpu, &q)?;
    }
    // Bytes that must never be restored from flash: identification, Win lock, time, VIA protocol.
    for (i, v) in [(0, 0x33), (21, 1), (35, 0x59), (41, 0x99), (49, 9), (60, 0xAB)] {
        cpu.grava8(CONFIG + i, v).map_err(texto)?;
    }
    cpu.grava8(CONFIG + 27, 0).map_err(texto)?; // regular F row
    Ok(())
}

/// The record stores the config with only the settings fields; the rest goes as 0.
fn mascarado(d: &[u8]) -> Vec<u8> {
    let mut v = d.to_vec();
    for (i, b) in v[..64].iter_mut().enumerate() {
        if !(VOLTAM.contains(&i) || i == BRANCO) {
            *b = 0;
        }
    }
    v
}

/// What RAM should contain after booting with `salvo` stored.
fn esperado_ao_ligar(salvo: &[u8], sem_salvo: &[u8]) -> Vec<u8> {
    let mut e = salvo.to_vec();
    let padrao = config_padrao();
    for i in 0..64 {
        e[i] = if VOLTAM.contains(&i) || i == BRANCO {
            salvo[i]
        } else {
            sem_salvo.get(i).copied().unwrap_or(padrao[i])
        };
    }
    e
}

pub fn testa(nova: &[u8]) -> Result<(), String> {
    let c = Cenario {
        nova: nova.to_vec(),
        antigo: antigo_falso(0x3A34, 21),
        novo_em: BANCO,
        prefere: BANCO,
    };
    let (mut f, r) = c.pede(c.recem_atualizado(), &CONFIRMAR, None)?;
    assert_eq!(r, Some(0));
    f.mem[SALVO[0]..SALVO[1] + 0x1000].fill(0xFF);
    // From here on, flash may only change in the two settings sectors.
    let base = Flash::nova(f.mem.clone());
    let nova_flash = |mem: &[u8]| {
        let mut f = Flash::nova(mem.to_vec());
        f.permitido = vec![SALVO[0]..SALVO[1] + 0x1000];
        f
    };
    let mut s = 0x5A1_7E5;

    // Nothing saved: as before (macros of the 1st record at 0x8A000).
    let mut f = nova_flash(&base.mem);
    let mut cpu = liga(&mut f).map_err(texto)?;
    let sem_salvo = ram(&mut cpu).map_err(texto)?;
    assert!(sem_salvo[DADOS - 512..] == base.mem[0x8_A000..0x8_A200]);
    let r = via(&mut cpu, &[4, 0x24]).map_err(texto)?;
    assert_eq!((r[4], r[5], r[13]), (0, 0, 0));

    // v9: battery (04 28) returns the firmware's battery-icon variables, without touching them.
    let gp = cpu.x[3];
    for (nivel, carga) in [(87u8, 0u8), (5, 1), (100, 2), (0, 0)] {
        cpu.grava8(gp + 1068, nivel).map_err(texto)?;
        cpu.grava8(gp + 1502, carga).map_err(texto)?;
        let r = via(&mut cpu, &[4, 0x28]).map_err(texto)?;
        assert_eq!(r[..7], [4, 0x28, 0, 0, 0, nivel, carga], "bateria {nivel}% carga {carga}");
        assert_eq!(cpu.le8(gp + 1068).map_err(texto)?, nivel);
        assert_eq!(cpu.le8(gp + 1502).map_err(texto)?, carga);
    }

    // Macros and keys through RAM (0x0E, 0x0F, 0x10, 0x12).
    muda_tudo(&mut cpu, &mut s)?;
    let agora = ram(&mut cpu).map_err(texto)?;
    for (cmd, base_ram, n, de) in [(0x0E, 0x8_0E94u32, 512u16, DADOS - 512), (0x12, 0x8_073C, 960, 448)] {
        for pos in (0..n).step_by(28) {
            let k = 28.min(n - pos) as u8;
            let r = via(&mut cpu, &[cmd, (pos >> 8) as u8, pos as u8, k]).map_err(texto)?;
            assert!(r[4..4 + k as usize] == agora[de + pos as usize..][..k as usize], "{cmd:#x} {pos}");
        }
        let _ = base_ram;
    }
    // Out of bounds: it only responds, nothing changes.
    for q in [&[0x0F, 1, 0xF0, 28, 1, 2, 3][..], &[0x0F, 0, 0, 29, 1], &[0x0E, 2, 0, 1], &[0x12, 3, 0xC0, 1]] {
        via(&mut cpu, q).map_err(texto)?;
        assert!(ram(&mut cpu).map_err(texto)? == agora, "{q:?}");
    }
    via(&mut cpu, &[0x10]).map_err(texto)?;
    assert!(ram(&mut cpu).map_err(texto)?[DADOS - 512..].iter().all(|&b| b == 0), "0x10 não zerou as macros");
    grava_ram(&mut cpu, 0x8_0E94, &agora[DADOS - 512..]).map_err(texto)?;

    // Wrong keyword, or during an image upload: rejected, nothing written.
    for q in [&[4, 0x23, b'S', b'A', b'X'][..], &[4, 0x25, b'A', b'P', b'X'], &[4, 0x23, 0, 0, 0]] {
        assert_eq!(via(&mut cpu, q).map_err(texto)?[4], 1);
    }
    grava_ram(&mut cpu, 0x9_3000, &[1, 0, 0, 0]).map_err(texto)?;
    assert_eq!(via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(texto)?[4], 1);
    grava_ram(&mut cpu, 0x9_3000, &[0; 4]).map_err(texto)?;
    assert_eq!(cpu.flash.operacoes, 0);

    // Save: sector A, sequence 1; the record is the expected one, byte for byte.
    let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(texto)?;
    assert_eq!((r[4], seq(&r, 5), r[9]), (0, 1, 0));
    let ops_salvar = cpu.flash.operacoes;
    let reg = registro(1, &mascarado(&agora));
    assert!(cpu.flash.mem[SALVO[0]..][..reg.len()] == reg[..], "registro diferente do esperado");
    let r = via(&mut cpu, &[4, 0x24]).map_err(texto)?;
    assert_eq!((r[4], r[5], seq(&r, 6), r[10], r[11], r[12], r[13]), (0, 1, 1, 1, 0x80, 7, 1));
    // Again, changing nothing: nothing is written.
    let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(texto)?;
    assert_eq!((r[4], seq(&r, 5), r[9], cpu.flash.operacoes), (0, 1, 1, ops_salvar));
    drop(cpu);

    // At power-up: the saved data comes back, except the config bytes that are not settings.
    let mut cpu = liga(&mut f).map_err(texto)?;
    let voltou = ram(&mut cpu).map_err(texto)?;
    assert!(voltou == esperado_ao_ligar(&agora, &sem_salvo), "não aplicou o salvo como devia");
    assert_eq!([0, 21, 35, 41, 49, 60].map(|i| voltou[i]), [0, 21, 35, 41, 49, 60].map(|i| sem_salvo[i]));
    assert_eq!(voltou[49], 11, "protocolo VIA");
    // Bytes outside the settings (time, protocol) don't count: RAM still counts as "equal to saved".
    cpu.grava8(CONFIG + 36, 0x42).map_err(texto)?;
    assert_eq!(via(&mut cpu, &[4, 0x24]).map_err(texto)?[13], 1);

    // Alternates sectors: 2 in B, 3 in A.
    for (n, setor) in [(2, 1), (3, 0)] {
        cpu.grava8(0x8_05AC, n as u8).map_err(texto)?;
        let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(texto)?;
        assert_eq!((r[4], seq(&r, 5)), (0, n));
        assert_eq!(via(&mut cpu, &[4, 0x24]).map_err(texto)?[5], setor + 1);
    }
    drop(cpu);
    let tres = f.mem.clone();

    // Power cuts at each operation of a save, with the newest in A and then in B.
    const SEMENTE: u64 = 0xD1CE_5EED;
    let mut cortes = 0;
    for inicio in [tres.clone(), {
        let mut f = nova_flash(&tres);
        let mut cpu = liga(&mut f).map_err(texto)?;
        cpu.grava8(0x8_05AC, 4).map_err(texto)?;
        assert_eq!(via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(texto)?[4], 0);
        drop(cpu);
        f.mem
    }] {
        let (antes, depois, ops) = {
            let mut f = nova_flash(&inicio);
            let mut cpu = liga(&mut f).map_err(texto)?;
            let antes = ram(&mut cpu).map_err(texto)?;
            muda_tudo(&mut cpu, &mut SEMENTE.clone())?;
            let depois = esperado_ao_ligar(&ram(&mut cpu).map_err(texto)?, &sem_salvo);
            let antes = esperado_ao_ligar(&antes, &sem_salvo);
            let r = via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']).map_err(texto)?;
            assert_eq!(r[4], 0);
            (antes, depois, cpu.flash.operacoes)
        };
        for op in 0..ops {
            for fase in [Fase::Antes, Fase::Durante, Fase::Durante, Fase::Depois] {
                let mut f = nova_flash(&inicio);
                let mut cpu = liga(&mut f).map_err(texto)?;
                muda_tudo(&mut cpu, &mut SEMENTE.clone())?;
                cpu.flash.corte = Some((op, fase, sorteia(&mut s)));
                match via(&mut cpu, &[4, 0x23, b'S', b'A', b'V']) {
                    Err(Parada::Corte) => {}
                    r => return Err(format!("operação {op} {fase:?}: não cortou ({r:?})")),
                }
                drop(cpu);
                // Power lost: flash restarts (no half-done operation, no cut marked).
                let mut f = nova_flash(&f.mem);
                let mut cpu = liga(&mut f).map_err(texto)?;
                let v = ram(&mut cpu).map_err(texto)?;
                assert!(v == antes || v == depois, "operação {op} {fase:?}: RAM misturada ao ligar");
                cortes += 1;
            }
        }
    }

    // Corrupted record: the other one is used; both corrupted: as if nothing were saved.
    let mut m = tres.clone();
    m[SALVO[0] + 16 + 700] ^= 0x20; // the newest (3, in A)
    let mut f = nova_flash(&m);
    let mut cpu = liga(&mut f).map_err(texto)?;
    let r = via(&mut cpu, &[4, 0x24]).map_err(texto)?;
    assert_eq!((r[5], seq(&r, 6)), (2, 2), "não caiu no outro setor");
    drop(cpu);
    m[SALVO[1] + 12] ^= 1; // B's CRC
    let mut f = nova_flash(&m);
    let mut cpu = liga(&mut f).map_err(texto)?;
    assert!(ram(&mut cpu).map_err(texto)? == sem_salvo, "registro estragado foi aplicado");
    assert_eq!(via(&mut cpu, &[4, 0x24]).map_err(texto)?[5], 0);
    drop(cpu);

    // Config with invalid fields (and a correct CRC): only the valid ones are restored.
    let mut d = agora.clone();
    for (i, v) in [(1, 30), (2, 12), (27, 5), (28, 9), (29, 10), (33, 4)] {
        d[i] = v;
    }
    let mut m = base.mem.clone();
    let reg = registro(9, &d);
    m[SALVO[1]..][..reg.len()].copy_from_slice(&reg);
    let mut f = nova_flash(&m);
    let mut cpu = liga(&mut f).map_err(texto)?;
    let v = ram(&mut cpu).map_err(texto)?;
    for i in [1, 2, 27, 28, 29, 33, 34, 43, 44, 46] {
        assert_eq!(v[i], sem_salvo[i], "campo inválido {i} aplicado (ou tela pela metade)");
    }
    for i in [3, 4, 5, 6, 7, 8, 9, 31, 32, 47] {
        assert_eq!(v[i], d[i], "campo válido {i} não aplicado");
    }
    assert!(v[64..] == d[64..]);
    drop(cpu);

    // Erase: both sectors; on reboot, as if nothing were saved. Cuts midway: never the older one.
    let mut f = nova_flash(&tres);
    let mut cpu = liga(&mut f).map_err(texto)?;
    assert_eq!(via(&mut cpu, &[4, 0x25, b'A', b'P', b'G']).map_err(texto)?[4], 0);
    let ops_apagar = cpu.flash.operacoes;
    assert!(cpu.flash.mem[SALVO[0]..SALVO[1] + 0x1000].iter().all(|&b| b == 0xFF));
    drop(cpu);
    let mut cpu = liga(&mut f).map_err(texto)?;
    assert!(ram(&mut cpu).map_err(texto)? == sem_salvo);
    drop(cpu);
    let mut f = nova_flash(&tres);
    let tres_ram = ram(&mut liga(&mut f).map_err(texto)?).map_err(texto)?;
    for op in 0..ops_apagar {
        for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
            let mut f = nova_flash(&tres);
            let mut cpu = liga(&mut f).map_err(texto)?;
            cpu.flash.corte = Some((op, fase, sorteia(&mut s)));
            assert!(matches!(via(&mut cpu, &[4, 0x25, b'A', b'P', b'G']), Err(Parada::Corte)));
            drop(cpu);
            let mut f = nova_flash(&f.mem);
            let v = ram(&mut liga(&mut f).map_err(texto)?).map_err(texto)?;
            assert!(v == tres_ram || v == sem_salvo, "apagar, operação {op} {fase:?}: voltou um salvo velho");
            cortes += 1;
        }
    }

    // Time: writes config 35-41 and calls the clock routine once; invalid, nothing.
    let mut f = nova_flash(&base.mem);
    let mut cpu = liga(&mut f).map_err(texto)?;
    let hora = [0x30, 0x45, 0x13, 3, 0x17, 0x12, 0x26];
    let mut q = vec![4, 0x26];
    q.extend(hora);
    let (r, chamadas) = via_rtc(&mut cpu, &q).map_err(texto)?;
    assert_eq!((r[4], chamadas), (0, vec![hora]));
    let mut ruins = 0;
    for (i, v) in [(0, 0x60), (0, 0x0A), (1, 0x5A), (2, 0x24), (3, 7), (4, 0), (4, 0x32), (5, 0), (5, 0x13), (6, 0x9A)] {
        let mut h = hora;
        h[i] = v;
        let mut q = vec![4, 0x26];
        q.extend(h);
        let (r, chamadas) = via_rtc(&mut cpu, &q).map_err(texto)?;
        assert_eq!((r[4], chamadas.len()), (1, 0), "hora inválida aceita: {h:x?}");
        ruins += 1;
    }
    for i in 0..7 {
        assert_eq!(cpu.le8(CONFIG + 35 + i).map_err(texto)?, hora[i as usize]);
    }
    for (i, v) in [(0, 0), (1, 0x59), (2, 0x23), (3, 6), (4, 0x31), (5, 1), (6, 0x99)] {
        let mut h = hora;
        h[i] = v;
        let mut q = vec![4, 0x26];
        q.extend(h);
        let (r, chamadas) = via_rtc(&mut cpu, &q).map_err(texto)?;
        assert_eq!((r[4], chamadas), (0, vec![h]));
    }
    assert_eq!(cpu.flash.operacoes, 0);
    println!(
        "ajustes salvos: config (só campos válidos), 85 cores, 4 camadas e macros voltam ao ligar; o resto da config não; salvar sem mudança não grava; {ops_salvar} operações por salvamento, setores alternados; {cortes} cortes (salvar e apagar) sem RAM misturada nem salvo velho; registro estragado ignorado; flash só muda em 0xC0000-0xC1FFF"
    );
    println!("macros e teclas pela RAM (0x0E/0x0F/0x10/0x12), limites respeitados; hora: 04 26 grava a config 35-41 e chama a rotina do relógio (0x20011CB8) uma vez; {ruins} horas inválidas recusadas");
    Ok(())
}
