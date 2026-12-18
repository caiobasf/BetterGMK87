//! Comando 0x04: identificação e troca de tela, conferindo até o quadro que o firmware busca.

use crate::cpu::{Cpu, Parada};
use crate::via;

const CONFIG: u32 = 0x8_0520;
/// Rotina que anima a tela, chamada pelo laço principal em todas as conexões (roda em RAM).
const ANIMA: u32 = 0x767C;
/// Diz se a tela ainda está ocupada com o envio anterior.
const OCUPADA: u32 = 0x7504;
/// Busca um quadro na memória de imagens: a0 = endereço.
const BUSCA: u32 = 0x2001_60AC;
const VOLTA: u32 = 0x1_FFF0;
const PRIMEIRA_PAGINA: u32 = 0x26;

/// Passa o tempo e devolve os próximos `n` quadros buscados (contados a partir do primeiro).
fn quadros(cpu: &mut Cpu, n: usize) -> Result<Vec<u32>, Parada> {
    let mut v = Vec::new();
    for _ in 0..200 {
        if v.len() == n {
            return Ok(v);
        }
        cpu.grava8(0x8_0C29, 0x7F)?; // contador de tempo da animação: já passou o atraso
        let envio = cpu.le8(0x8_0E10)?;
        cpu.grava8(0x8_0E10, envio & !0x10)?; // o quadro anterior já foi para a tela
        cpu.pc = ANIMA;
        cpu.x[1] = VOLTA;
        loop {
            match cpu.roda_ate(&[VOLTA, OCUPADA, BUSCA], &[])? {
                OCUPADA => cpu.x[10] = 0,
                BUSCA => v.push((cpu.x[10] >> 16) - PRIMEIRA_PAGINA),
                _ => break,
            }
            cpu.pc = cpu.x[1];
        }
    }
    Err(Parada::Erro(format!(
        "a animação não buscou quadros: {v:?}"
    )))
}

pub fn testa(cpu: &mut Cpu) -> Result<(), Parada> {
    let config = |cpu: &mut Cpu| {
        (0..64)
            .map(|i| cpu.le8(CONFIG + i))
            .collect::<Result<Vec<_>, _>>()
    };
    let flash = cpu.flash.mem.clone();

    let r = via(cpu, &[4, 0])?;
    let c = config(cpu)?;
    assert_eq!(r[..7], [4, 0, b'K', b'S', 9, 255, 1]);
    assert_eq!(r[12], 0x3F, "recursos 2 (v9)");
    assert_eq!(r[7..12], [c[0x21], c[0x22], c[0x2E], c[0x2B], c[0x2C]]);

    // (modo, q0, q1, atraso) -> quadros que devem aparecer, em ordem
    for (modo, q0, q1, atraso) in [
        (1u8, 3u8, 2u8, 100u16),
        (2, 3, 2, 60),
        (2, 34, 1, 1000),
        (2, 89, 1, 60),
        (1, 89, 1, 300),
        (2, 4, 12, 80),
    ] {
        let antes = config(cpu)?;
        let [a, b] = atraso.to_le_bytes();
        let r = via(cpu, &[4, 1, modo, q0, q1, a, b])?;
        assert_eq!(r[..3], [4, 1, 0]);
        let mut esperada = antes;
        for (i, v) in [(0x21, modo), (0x22, q0), (0x2E, q1), (0x2B, a), (0x2C, b)] {
            esperada[i] = v;
        }
        assert_eq!(config(cpu)?, esperada, "mudou outro byte da config");
        let (ini, n) = if modo == 1 { (0, q0) } else { (q0, q1) };
        let volta = usize::from(n) + 2;
        let certo: Vec<u32> = (0..volta)
            .map(|i| u32::from(ini) + (i % usize::from(n)) as u32)
            .collect();
        assert_eq!(quadros(cpu, volta)?, certo, "modo {modo}, {q0}/{q1}");
    }

    let antes = config(cpu)?;
    for ruim in [
        [4, 1, 3, 1, 1, 100, 0],
        [4, 1, 1, 0, 1, 100, 0],
        [4, 1, 1, 1, 0, 100, 0],
        [4, 1, 1, 90, 1, 100, 0],
        [4, 1, 1, 200, 100, 100, 0],
        [4, 1, 1, 1, 1, 59, 0],
        [4, 1, 255, 255, 255, 255, 255],
    ] {
        assert_eq!(via(cpu, &ruim)?[..3], [4, 1, 1], "aceitou {ruim:?}");
    }
    let r = via(cpu, &[4, 9])?;
    assert_eq!((r[0], r[2]), (1, 9));
    assert_eq!(config(cpu)?, antes);
    assert!(cpu.flash.mem == flash, "gravou na flash");
    println!("troca de tela pelo 2.4G: quadros certos em 6 trocas; 8 pedidos ruins recusados; nada gravado");
    Ok(())
}
