//! Copia os desenhos originais do teclado (relógio, bateria, conexão e abertura). Só leitura.
//!
//! uso: desenhos PASTA_NOVA     (a pasta é criada; use backup/, que fica fora do git)
//!
//! Precisa do cabo e do firmware do projeto v5. Deixe a tela numa imagem, não no relógio, e não use as
//! teclas durante a cópia: se a tela desenhar algo no meio, o trecho é lido de novo.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use gravador::copia::PortaVia;
use gravador::desenhos::{identifica, le_imagens, ABERTURA, SISTEMA};

struct Cabo(hidapi::HidDevice);

impl PortaVia for Cabo {
    fn envia(&mut self, p: &[u8; 32]) -> Result<(), String> {
        let mut b = [0; 33]; // byte 0 = report ID, que a interface não usa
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

fn mostra(nome: &str, total: usize) -> impl FnMut(usize) + '_ {
    let mut ultimo = usize::MAX;
    move |n| {
        let pct = n * 100 / total;
        if pct != ultimo {
            ultimo = pct;
            print!("\r{nome}: {}%  ", pct.min(100));
            let _ = std::io::stdout().flush();
        }
    }
}

/// Cada algarismo da hora começa com a posição dele na tela (x0, y0 e o fim, que não
/// entra) e tem 32×56 pixels.
fn algarismos_no_lugar(sistema: &[u8]) -> bool {
    (0..10).all(|i| {
        let c = &sistema[0x1_EDB0 + i * 0xE08..];
        let v = |k: usize| i32::from(u16::from_be_bytes([c[k], c[k + 1]]));
        (v(4) - v(0), v(6) - v(2)) == (32, 56)
    })
}

fn roda() -> Result<(), String> {
    let pasta = std::env::args().nth(1).ok_or("uso: desenhos PASTA_NOVA")?;
    let pasta = Path::new(&pasta);
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let info = api
        .device_list()
        .find(|d| (d.vendor_id(), d.product_id(), d.usage_page()) == (0x320F, 0x5055, 0xFF60))
        .ok_or("teclado não encontrado no cabo")?;
    let mut cabo = Cabo(info.open_device(&api).map_err(|e| e.to_string())?);
    println!("firmware do projeto v{}", identifica(&mut cabo)?);
    std::fs::create_dir(pasta).map_err(|e| format!("{}: {e}", pasta.display()))?;
    // O mais importante primeiro.
    for (nome, faixa) in [("sistema", SISTEMA), ("abertura", ABERTURA)] {
        let (inicio, total) = (faixa.start, faixa.len());
        let d = le_imagens(&mut cabo, faixa, mostra(nome, total))?;
        let p = pasta.join(format!("{nome}_{inicio:06x}.bin"));
        std::fs::write(&p, &d).map_err(|e| e.to_string())?;
        println!(
            "\rsalvo: {} ({total} bytes, CRC32 {:#010X})",
            p.display(),
            gravador::crc32(&d)
        );
        if nome == "sistema" {
            println!(
                "algarismos do relógio: {}",
                if algarismos_no_lugar(&d) {
                    "onde o mapa do V0111 diz"
                } else {
                    "NÃO estão onde o mapa diz; a cópia vale, o mapa não"
                }
            );
        }
    }
    println!("cópia completa; cada trecho foi lido duas vezes e conferido por CRC");
    Ok(())
}

fn main() {
    if let Err(e) = roda() {
        eprintln!("\nERRO: {e}");
        std::process::exit(1);
    }
}
