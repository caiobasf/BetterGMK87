//! Runs the firmware's lighting effects and records the colors of the 85 LEDs at each step, for the app's preview.

use crate::cpu::{Cpu, Parada};
use crate::ESPERA;

const GP: u32 = 0x8_0800;
const CONFIG: u32 = GP - 736;
const LEDS: u32 = GP + 5076;
const TROCA: u32 = 0x2000_CF70;
const TECLAS: u32 = 0x2000_B9EC;
const PASSO: u32 = 0x2000_D25C;
/// Time count the effect waits to exceed the speed threshold.
const TEMPO: u32 = GP + 1621;
const N: u32 = 85;
const CADA_TECLA: usize = 260;
/// Time units per effect, and how many units apart to record a frame.
const DURACAO: usize = 4800;
const AMOSTRA: usize = 24;
const VOLTA: u32 = 0x1_FFF0;

fn chama(cpu: &mut Cpu, pc: u32) -> Result<(), Parada> {
    cpu.pc = pc;
    cpu.x[1] = VOLTA;
    cpu.roda(VOLTA, &[ESPERA]).map(|_| ())
}

/// Configures the lights and returns `quadros` readings, one per time unit.
pub fn efeito(cpu: &mut Cpu, ajuste: &[(u32, u8)], quadros: usize) -> Result<Vec<Vec<u8>>, Parada> {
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
    cpu.grava8(TEMPO, 0)?;
    for c in 0..24 {
        for base in [4940, 4964, 4988] {
            cpu.grava8(GP + base + c, 0)?;
        }
    }
    // Per-key color (mode 0x55): a gradient to check the ordering.
    for i in 0..N {
        for (k, v) in [(i * 3) as u8, 0, 255 - (i * 3) as u8]
            .into_iter()
            .enumerate()
        {
            cpu.grava8(GP - 596 + 3 * i + k as u32, v)?;
        }
    }
    for i in 0..264 {
        cpu.grava8(LEDS + i, 0)?;
    }
    chama(cpu, TROCA)?;
    let mut v = Vec::new();
    for _ in 0..quadros {
        // Counters that the firmware's timer interrupt increments.
        for o in [1621, 1642, 1620, 1585] {
            let t = cpu.le8(GP + o)?;
            cpu.grava8(GP + o, t.saturating_add(1))?;
        }
        for o in [1623, 1624] {
            let t = cpu.le8(GP + o)?;
            cpu.grava8(GP + o, t.wrapping_add(1))?;
        }
        // Simulated key presses: one every `CADA_TECLA` steps.
        let (n, linha) = (v.len() % CADA_TECLA, (v.len() / CADA_TECLA) as u32);
        let (col, bit) = (linha * 7 % 14, 1u8 << (linha * 3 % 5));
        if n == 5 || n == 45 {
            for base in [4940, 4988] {
                cpu.grava8(GP + base + col, if n == 5 { bit } else { 0 })?;
            }
            cpu.x[10] = col;
            chama(cpu, TECLAS)?;
        }
        chama(cpu, PASSO)?;
        v.push(
            (0..3 * N)
                .map(|i| cpu.le8(LEDS + i))
                .collect::<Result<_, _>>()?,
        );
    }
    Ok(v)
}

/// Writes one frame every `AMOSTRA` steps to a file: 19 effects plus the per-key color one × frames × 85 LEDs × RGB.
pub fn explora(
    cpu: &mut Cpu,
    saida: &str,
    velocidade: u8,
    arco: u8,
    matiz: u8,
) -> Result<(), String> {
    let mut tudo = Vec::new();
    for e in (0..19u8).chain([0x55]) {
        let q = efeito(
            cpu,
            &[
                (1, e),
                (2, 9),
                (3, velocidade),
                (4, 0),
                (5, arco),
                (6, 255),
                (7, 0),
                (8, 0),
                (9, matiz),
                (45, 0),
                (47, 0),
            ],
            DURACAO,
        )
        .map_err(|x| format!("efeito {e}: {x:?}"))?;
        let muda = q.windows(2).filter(|w| w[0] != w[1]).count();
        println!(
            "efeito {e:2}: {muda} mudanças; máximo {:?}",
            q.iter().flatten().max()
        );
        tudo.extend(q.into_iter().step_by(AMOSTRA).flatten());
    }
    std::fs::write(saida, tudo).map_err(|e| e.to_string())
}
