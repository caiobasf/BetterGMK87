//! Talks to the project firmware (VIA `0x04`), over the cable or the 2.4G receiver.
//!
//! tela                                shows who responds and the current screen
//! tela confirmar                      the image becomes the one kept after power-up (writes; cable only)
//! tela voltar                         the V0105 comes back after power-up (writes; cable only)
//! tela MODO QUADROS0 QUADROS1 ATRASO  switches the screen until power-off (fields in firmware/README.md)

use std::time::{Duration, Instant};

use gravador::copia::{le_flash, PortaVia};

struct Hid(hidapi::HidDevice);

impl PortaVia for Hid {
    fn envia(&mut self, p: &[u8; 32]) -> Result<(), String> {
        let mut b = [0; 33]; // byte 0 = report ID, which the interface doesn't use
        b[1..].copy_from_slice(p);
        self.0.write(&b).map(|_| ()).map_err(|e| e.to_string())
    }

    fn recebe(&mut self, espera: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut r = [0; 64];
        let n = self
            .0
            .read_timeout(&mut r, espera.as_millis() as i32)
            .map_err(|e| e.to_string())?;
        Ok((n > 0).then(|| r[..n].to_vec()))
    }
}

fn pede(h: &mut Hid, pedido: &[u8]) -> Result<Vec<u8>, String> {
    let mut p = [0; 32];
    p[..pedido.len()].copy_from_slice(pedido);
    let t = Instant::now();
    h.envia(&p)?;
    let r = h
        .recebe(Duration::from_secs(5))?
        .ok_or("sem resposta; não repetir")?;
    println!("resposta em {:.1?}: {:02x?}", t.elapsed(), &r[..12]);
    if r[..2] != pedido[..2] {
        return Err("o teclado não está com o firmware do projeto".into());
    }
    Ok(r)
}

fn roda() -> Result<(), String> {
    let fixo = match std::env::args().nth(1).as_deref() {
        Some("confirmar") => Some([4, 2, b'S', b'I', b'M']),
        Some("voltar") => Some([4, 3, b'V', b'O', b'L']),
        _ => None,
    };
    let args = std::env::args()
        .skip(if fixo.is_some() { 2 } else { 1 })
        .map(|a| a.parse::<u16>().map_err(|e| format!("{a}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let acha = |pid| {
        api.device_list()
            .find(move |d| (d.vendor_id(), d.product_id(), d.usage_page()) == (0x320F, pid, 0xFF60))
    };
    let (nome, info) = match (acha(0x5055), acha(0x5088)) {
        (Some(d), _) => ("cabo", d),
        (None, Some(d)) => ("receptor 2.4G", d),
        _ => return Err("nem teclado no cabo nem receptor 2.4G".into()),
    };
    println!("por {nome}");
    let mut h = Hid(info.open_device(&api).map_err(|e| e.to_string())?);
    let r = pede(&mut h, &[4, 0])?;
    if &r[2..4] != b"KS" {
        return Err("identificação errada".into());
    }
    println!(
        "firmware do projeto v{}, recursos {:#04b}, conexão {} (2 cabo, 1 2.4G)",
        r[4], r[5], r[6]
    );
    println!(
        "tela: modo {}, quadros {}/{}, atraso {} ms",
        r[7],
        r[8],
        r[9],
        u16::from_le_bytes([r[10], r[11]])
    );
    if let Some(pedido) = fixo {
        if nome != "cabo" || r[5] & 4 == 0 {
            return Err("só pelo cabo, e com uma imagem que tenha esse comando".into());
        }
        let r = pede(&mut h, &pedido)?;
        if r[2] != 0 {
            return Err("o teclado recusou; confira os bancos com `tela` antes de desligar".into());
        }
        println!("feito");
    }
    match args[..] {
        [] => {
            for banco in [0, 0x4_0000] {
                let c = le_flash(&mut h, banco + 0x18, 12, |_| {})?;
                println!(
                    "banco {banco:#x}: tamanho {:#x}, {}",
                    u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    if c[8] == 0x4B {
                        "liga na próxima vez"
                    } else {
                        "desativado"
                    }
                );
            }
        }
        [modo, q0, q1, atraso] if modo.max(q0).max(q1) <= 255 => {
            let [a, b] = atraso.to_le_bytes();
            let r = pede(&mut h, &[4, 1, modo as u8, q0 as u8, q1 as u8, a, b])?;
            println!(
                "{}",
                if r[2] == 0 {
                    "tela trocada"
                } else {
                    "pedido recusado"
                }
            );
        }
        _ => return Err("uso: tela [MODO QUADROS0 QUADROS1 ATRASO_MS]".into()),
    }
    Ok(())
}

fn main() {
    if let Err(e) = roda() {
        eprintln!("ERRO: {e}");
        std::process::exit(1);
    }
}
