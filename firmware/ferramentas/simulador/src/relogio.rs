//! O relógio original: que desenhos o firmware busca na memória de imagens e onde os põe na tela.
//!
//! Roda o código real da animação em modo relógio, com a cópia dos desenhos do sistema no papel da
//! memória de imagens. Cada busca (`0x200160AC`: endereço, tamanho) e cada retângulo levado ao LCD
//! (`0x20007514`: x0, y0, x1, y1) são anotados.

use crate::cpu::{Cpu, Parada};
use crate::ESPERA;

const GP: u32 = 0x8_0800;
const CONFIG: u32 = GP - 736;
const ANIMA: u32 = 0x767C;
const BUSCA: u32 = 0x2001_60AC;
const FIM_DMA: u32 = 0x2000_FD5C;
const LCD: u32 = 0x7464;
const REDESENHA: u32 = 0x2001_D1FC;
const QUADRO: u32 = 0x8_251C;
const DMA: u32 = GP + 1452;
const VOLTA: u32 = 0x1_FFF0;
/// Hora lida do relógio do chip: +1 minuto, +2 hora, +3 dia, +5 mês.
const HORA: u32 = GP + 1668;
/// Lê o relógio do chip (I2C) para `HORA`: pulada, para a hora ser a do teste.
const LE_RTC: u32 = 0x2001_1E5C;

#[derive(Debug, PartialEq)]
pub enum Passo {
    Busca(u32, u32),
    Lcd([u32; 4]),
}

/// Liga o modo relógio e anota as buscas e os desenhos até a tela parar de mudar.
pub fn roda(
    cpu: &mut Cpu,
    sistema: &[u8],
    hora: [u8; 4],
    extra: &[(u32, u8)],
) -> Result<Vec<Passo>, Parada> {
    cpu.solto = true;
    cpu.grava8(CONFIG + 33, 0)?; // modo da tela: relógio
    for (o, v) in [(1039u32, 2u8), (1068, 60), (1502, 0), (1453, 0)] {
        cpu.grava8(GP + o, v)?;
    }
    let [h, m, d, mes] = hora;
    for (o, v) in [(1, m), (2, h), (3, d), (5, mes)] {
        cpu.grava8(HORA + o, v)?;
    }
    for &(a, v) in extra {
        cpu.grava8(a, v)?;
    }
    cpu.grava8(DMA, 0)?;
    cpu.pc = REDESENHA;
    cpu.x[1] = VOLTA;
    cpu.roda(VOLTA, &[ESPERA])?;
    let mut v = Vec::new();
    let mut parado = 0;
    for _ in 0..400 {
        let antes = v.len();
        cpu.pc = ANIMA;
        cpu.x[1] = VOLTA;
        loop {
            match cpu.roda_ate(&[VOLTA, BUSCA, LCD, FIM_DMA], &[ESPERA, LE_RTC])? {
                VOLTA => break,
                BUSCA => {
                    let (a, n) = (cpu.x[10], cpu.x[11]);
                    v.push(Passo::Busca(a, n));
                    for i in 0..n {
                        let b = sistema.get((a + i) as usize).copied().unwrap_or(0xFF);
                        cpu.grava8(QUADRO + i, b)?;
                    }
                    cpu.grava8(DMA, 0xFF)?; // a leitura terminou
                }
                LCD => {
                    assert_eq!(cpu.x[14], QUADRO + 8, "desenho fora do buffer");
                    v.push(Passo::Lcd([cpu.x[10], cpu.x[11], cpu.x[12], cpu.x[13]]));
                }
                _ => {}
            }
            cpu.pc = cpu.x[1];
        }
        parado = if v.len() == antes { parado + 1 } else { 0 };
        if parado > 20 {
            return Ok(v);
        }
    }
    Err(Parada::Erro("o relógio não parou de desenhar".into()))
}

fn cabecalho(s: &[u8], a: u32) -> [u32; 4] {
    std::array::from_fn(|i| u32::from(u16::from_be_bytes([s[a as usize + 2 * i], s[a as usize + 2 * i + 1]])))
}

/// Mostra o mapa e confere: cada busca é desenhada no lugar do cabeçalho (mais o deslocamento do algarismo).
pub fn mapa(cpu: &mut Cpu, sistema: &[u8]) -> Result<(), String> {
    let e = |x: Parada| format!("{x:?}");
    let passos = roda(cpu, sistema, [13, 47, 25, 12], &[]).map_err(e)?;
    let mut ultima = None;
    for p in &passos {
        match *p {
            Passo::Busca(a, n) => {
                ultima = Some(a);
                println!("busca {a:#07x}, {n:#06x} bytes, cabeçalho {:?}", cabecalho(sistema, a));
            }
            Passo::Lcd(r) => {
                let a = ultima.ok_or("desenho sem busca")?;
                let c = cabecalho(sistema, a);
                let dx = r[0] - c[0];
                assert_eq!([r[1], r[2] - dx, r[3]], [c[1], c[2], c[3]], "não usou o cabeçalho");
                println!("    LCD {r:?} (x + {dx})");
            }
        }
    }
    Ok(())
}

/// Cabeçalhos mudados: o desenho acompanha; cabeçalhos estragados não chegam ao LCD (só na v7).
pub fn guarda(cpu: &mut Cpu, sistema: &[u8], v7: bool) -> Result<(), String> {
    let e = |x: Parada| format!("{x:?}");
    let algarismos = 0x1_EDB0u32;
    let dados = |cabeca: [u16; 4]| {
        let mut s = sistema.to_vec();
        for k in 0..10 {
            for (i, c) in cabeca.iter().enumerate() {
                s[(algarismos + k * 0xE08) as usize + 2 * i..][..2].copy_from_slice(&c.to_be_bytes());
            }
        }
        s
    };
    let lcd_algarismos = |p: &[Passo]| -> Vec<[u32; 4]> {
        let mut ultima = 0;
        p.iter()
            .filter_map(|x| match *x {
                Passo::Busca(a, _) => {
                    ultima = a;
                    None
                }
                Passo::Lcd(r) if (algarismos..algarismos + 10 * 0xE08).contains(&ultima) => Some(r),
                Passo::Lcd(_) => None,
            })
            .collect()
    };
    // Os 4 algarismos 10 px para a direita e 20 px para baixo: mesmo tamanho, outro lugar.
    let p = roda(cpu, &dados([26, 68, 58, 124]), [13, 47, 25, 12], &[]).map_err(e)?;
    let r = lcd_algarismos(&p);
    assert_eq!(
        r,
        [[26, 68, 58, 124], [58, 68, 90, 124], [106, 68, 138, 124], [138, 68, 170, 124]]
    );
    println!("cabeçalho dos algarismos mudado: os 4 foram para o lugar novo ({r:?})");
    for (nome, c) in [
        ("apagado (FF)", [0xFFFF; 4]),
        ("x1 > 240", [200, 48, 232, 104]), // o último algarismo vai a 344
        ("y1 > 135", [16, 100, 48, 156]),
        ("x0 = x1", [16, 48, 16, 104]),
        ("y0 > y1", [16, 104, 48, 48]),
    ] {
        let p = roda(cpu, &dados(c), [13, 47, 25, 12], &[]).map_err(e)?;
        let r = lcd_algarismos(&p);
        let fora = r.iter().filter(|q| !(q[0] < q[2] && q[2] <= 240 && q[1] < q[3] && q[3] <= 135)).count();
        let outros = p.iter().filter(|x| matches!(x, Passo::Lcd(_))).count() - r.len();
        println!("cabeçalho {nome}: {} desenhos no LCD, {fora} fora da tela; os outros itens: {outros} desenhos", r.len());
        if v7 {
            assert_eq!(outros, 10, "{nome}: o relógio parou");
        }
        if v7 {
            assert_eq!(fora, 0, "{nome}: chegou ao LCD");
        }
    }
    Ok(())
}
