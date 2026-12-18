//! Side LED (below Page Down): the firmware's modes and the v7 requests `04 1F`/`04 20`.
//!
//! These are 3 RGB LEDs, numbers 85–87 in the color frame (`gp+5076`, table `0x20021574`). The config
//! uses bytes 28 (mode 0–6), 29 (brightness 0–9), 31 (rainbow, 0 or non-0) and 32 (color, index into
//! the 256-color table at `0x200211A4`).

use crate::cpu::{Cpu, Parada};
use crate::{via, ESPERA};

const GP: u32 = 0x8_0800;
const CONFIG: u32 = GP - 736;
const LEDS: u32 = GP + 5076;
const PASSO: u32 = 0x2000_D25C;
const RECOMECA: u32 = 0x2000_CF2C;
const VOLTA: u32 = 0x1_FFF0;

fn chama(cpu: &mut Cpu, pc: u32) -> Result<(), Parada> {
    cpu.pc = pc;
    cpu.x[1] = VOLTA;
    cpu.roda(VOLTA, &[ESPERA]).map(|_| ())
}

/// Colors of the 3 side LEDs at each step, with the requested config.
fn roda(cpu: &mut Cpu, ajuste: &[(u32, u8)], passos: usize) -> Result<Vec<[[u8; 3]; 3]>, Parada> {
    cpu.solto = true;
    for &(i, v) in ajuste {
        cpu.grava8(CONFIG + i, v)?;
    }
    for (o, v) in [
        (1680, 100),
        (1453, 0),
        (1504, 0),
        (1386, 0),
        (1235, 0),
        (1039, 1),
        (1385, 0),
        (1384, 0),
    ] {
        cpu.grava8(GP + o, v)?;
    }
    for i in 0..264 {
        cpu.grava8(LEDS + i, 0)?;
    }
    chama(cpu, RECOMECA)?;
    let mut v = Vec::new();
    for _ in 0..passos {
        for o in [1621, 1642, 1620, 1585] {
            let t = cpu.le8(GP + o)?;
            cpu.grava8(GP + o, t.saturating_add(1))?;
        }
        for o in [1623, 1624] {
            let t = cpu.le8(GP + o)?;
            cpu.grava8(GP + o, t.wrapping_add(1))?;
        }
        chama(cpu, PASSO)?;
        let mut q = [[0u8; 3]; 3];
        for (l, c) in q.iter_mut().enumerate() {
            for (k, b) in c.iter_mut().enumerate() {
                *b = cpu.le8(LEDS + 3 * (85 + l as u32) + k as u32)?;
            }
        }
        v.push(q);
    }
    Ok(v)
}

fn resume(q: &[[[u8; 3]; 3]]) -> String {
    let mut cores: Vec<[u8; 3]> = q.iter().flatten().copied().collect();
    cores.sort();
    cores.dedup();
    let iguais = q.iter().all(|f| f[0] == f[1] && f[1] == f[2]);
    let muda = q.windows(2).filter(|w| w[0] != w[1]).count();
    let maximo = q.iter().flatten().flatten().max().copied().unwrap_or(0);
    let amostra: Vec<String> = q
        .iter()
        .step_by(q.len() / 6)
        .take(6)
        .map(|f| format!("{:02x?}", f[0]))
        .collect();
    format!(
        "{:3} cores, {:4} mudanças, máx {:3}, 3 iguais: {:5} | LED 85: {}",
        cores.len(),
        muda,
        maximo,
        iguais,
        amostra.join(" ")
    )
}

/// Shows what each mode does (only reads the firmware).
pub fn explora(cpu: &mut Cpu) -> Result<(), String> {
    let e = |x: Parada| format!("{x:?}");
    let base = [(1u32, 0u8), (2, 9), (3, 2), (5, 0), (29, 9), (30, 0), (32, 3)];
    for modo in 0..=7u8 {
        for arco in [0u8, 0xFF] {
            let mut a = base.to_vec();
            a.extend([(28, modo), (31, arco)]);
            let q = roda(cpu, &a, 3000).map_err(e)?;
            println!("modo {modo} arco-íris {arco:3}: {}", resume(&q));
        }
    }
    // Byte 30 and the main effect: do they change anything?
    for modo in 0..=6u8 {
        let mut a = base.to_vec();
        a.extend([(28, modo), (31, 0)]);
        let q0 = roda(cpu, &a, 1500).map_err(e)?;
        let mut b = a.clone();
        b.push((30, 7));
        let q1 = roda(cpu, &b, 1500).map_err(e)?;
        let mut c = a.clone();
        c.extend([(1, 7), (3, 0)]);
        let q2 = roda(cpu, &c, 1500).map_err(e)?;
        let mut d = a.clone();
        d.push((2, 3));
        let q3 = roda(cpu, &d, 1500).map_err(e)?;
        let mut f = a.clone();
        f.push((29, 4));
        let q4 = roda(cpu, &f, 1500).map_err(e)?;
        println!(
            "modo {modo}: byte 30 muda? {}  efeito principal muda? {}  brilho principal muda? {}  brilho lateral muda? {}",
            q0 != q1,
            q0 != q2,
            q0 != q3,
            q0 != q4
        );
    }
    // Colors: does byte 32 index the 256-color table?
    for cor in [0u8, 1, 5, 7, 100, 255] {
        let mut a = base.to_vec();
        a.extend([(28, 3), (31, 0), (32, cor), (2, 9)]);
        let q = roda(cpu, &a, 300).map_err(e)?;
        let t = 0x2_11A4 + 3 * usize::from(cor);
        println!(
            "modo 3 cor {cor:3}: LED {:02x?}, tabela {:02x?}",
            q[299][0],
            &cpu.flash.mem[0x4_0000 + t..][..3]
        );
    }
    Ok(())
}

/// v7 requests `04 1F` (set) and `04 20` (read).
pub fn testa(cpu: &mut Cpu) -> Result<(), String> {
    let e = |x: Parada| format!("{x:?}");
    let config = |cpu: &mut Cpu| {
        (0..64)
            .map(|i| cpu.le8(CONFIG + i))
            .collect::<Result<Vec<_>, _>>()
    };
    let flash = cpu.flash.mem.clone();
    for (modo, brilho, arco, cor) in [(0u8, 9u8, 1u8, 0u8), (2, 5, 0, 200), (3, 0, 0, 7), (6, 9, 1, 255), (1, 1, 0, 3)] {
        let antes = config(cpu).map_err(e)?;
        let r = via(cpu, &[4, 0x1F, 0, 0, 0, modo, brilho, arco, cor]).map_err(e)?;
        assert_eq!(r[..5], [4, 0x1F, 0, 0, 0], "recusou {modo} {brilho} {arco} {cor}");
        let depois = config(cpu).map_err(e)?;
        let mut certo = antes.clone();
        (certo[28], certo[29], certo[31], certo[32]) = (modo, brilho, if arco == 1 { 0xFF } else { 0 }, cor);
        assert_eq!(depois, certo, "mudou outro byte da config");
        let r = via(cpu, &[4, 0x20]).map_err(e)?;
        assert_eq!(r[4..9], [0, modo, brilho, arco, cor]);
        // What the firmware draws after the adjustment is the same as what the requested config draws.
        let q = roda(cpu, &[], 400).map_err(e)?;
        let p = roda(cpu, &[(28, modo), (29, brilho), (31, certo[31]), (32, cor)], 400).map_err(e)?;
        assert_eq!(q, p);
    }
    let antes = config(cpu).map_err(e)?;
    for ruim in [
        &[4, 0x1F, 0, 0, 0, 7, 0, 0, 0][..],
        &[4, 0x1F, 0, 0, 0, 0, 10, 0, 0],
        &[4, 0x1F, 0, 0, 0, 0, 0, 2, 0],
        &[4, 0x1F, 0, 0, 0, 255, 255, 255, 255],
    ] {
        assert_eq!(via(cpu, ruim).map_err(e)?[4], 1, "aceitou {ruim:02x?}");
    }
    assert_eq!(config(cpu).map_err(e)?, antes, "pedido recusado mudou a config");
    assert!(cpu.flash.mem == flash, "mexeu na flash do chip");
    println!("LED lateral: 5 ajustes conferidos na config e no desenho dos LEDs 85-87; 4 pedidos inválidos recusados");
    Ok(())
}
