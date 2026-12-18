//! Copies the V0105 and the chip's entire flash, with the keyboard on the cable and running the
//! test image. Read-only.
//!
//! usage: copia PASTA_NOVA     (the folder is created; use backup/, which is kept out of git)

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use gravador::copia::{identifica, le_firmware, le_flash, PortaVia};
use gravador::CRC_V0105;

struct Cabo(hidapi::HidDevice);

impl PortaVia for Cabo {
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

fn roda() -> Result<(), String> {
    let pasta = std::env::args().nth(1).ok_or("uso: copia PASTA_NOVA")?;
    let pasta = Path::new(&pasta);
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let info = api
        .device_list()
        .find(|d| (d.vendor_id(), d.product_id(), d.usage_page()) == (0x320F, 0x5055, 0xFF60))
        .ok_or("teclado não encontrado no cabo")?;
    println!("teclado: revisão USB {:04x}", info.release_number());
    if info.release_number() == 0x0105 {
        return Err("o teclado está com o V0105, que não permite a cópia".into());
    }
    let mut cabo = Cabo(info.open_device(&api).map_err(|e| e.to_string())?);
    println!("imagem de teste, versão {}", identifica(&mut cabo)?);
    std::fs::create_dir(pasta).map_err(|e| format!("{}: {e}", pasta.display()))?;
    let grava = |nome: &str, d: &[u8]| {
        let p = pasta.join(nome);
        std::fs::write(&p, d).map_err(|e| e.to_string())?;
        println!("\rsalvo: {} ({} bytes)", p.display(), d.len());
        Ok::<_, String>(())
    };

    // Most important first.
    let mut achou = false;
    for banco in [0, 0x4_0000] {
        match le_firmware(&mut cabo, banco, mostra("firmware", 0x2_2000)) {
            Ok((img, crc)) => {
                achou |= crc == CRC_V0105;
                let nome = if crc == CRC_V0105 {
                    "gmk87_v0105.bin".into()
                } else {
                    format!("banco_{banco:05x}_{crc:08X}.bin")
                };
                grava(&nome, &img)?;
            }
            Err(e) => println!("\rbanco {banco:#x}: {e}"),
        }
    }
    grava(
        "flash_1mb.bin",
        &le_flash(&mut cabo, 0, 0x10_0000, mostra("flash inteira", 0x10_0000))?,
    )?;
    if !achou {
        return Err("o V0105 NÃO foi achado. Não desligue o teclado: pode não haver volta".into());
    }
    println!("V0105 copiado e conferido: CRC32 {CRC_V0105:#010X}");
    Ok(())
}

fn main() {
    if let Err(e) = roda() {
        eprintln!("\nERRO: {e}");
        std::process::exit(1);
    }
}
