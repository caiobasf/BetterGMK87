//! Flashes a firmware onto the keyboard over the cable. **Can brick the keyboard** (firmware/README.md).
//!
//! gravador IMAGEM.bin                 checks the image and the keyboard; sends nothing
//! gravador IMAGEM.bin --gravar CRC32  flashes, after checking everything and asking for confirmation
//!
//! Do not run with `--gravar` without the keyboard owner's explicit OK for that specific flash.

use std::io::Write;
use std::time::Duration;

use gravador::{confere_imagem, crc_do_teclado, envia_imagem, Porta, CRC_V0105, CRC_V0111};

const VID: u16 = 0x320F;
const PID_CABO: u16 = 0x5055;
const USAGE_PAGE: u16 = 0xFFEF;
const REVISAO: u16 = 0x0105;

struct Cabo(hidapi::HidDevice);

impl Porta for Cabo {
    fn envia(&mut self, p: &[u8; 64]) -> Result<(), String> {
        match self.0.write(p) {
            Ok(64) => Ok(()),
            Ok(n) => Err(format!("só {n} bytes enviados")),
            Err(e) => Err(e.to_string()),
        }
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

/// The app talks to the keyboard over another interface and could interfere.
fn app_aberto() -> Result<bool, String> {
    let s = std::process::Command::new("tasklist")
        .args(["/fi", "imagename eq gmk87-claude.exe", "/fo", "csv", "/nh"])
        .output()
        .map_err(|e| format!("não deu para ver se o app está aberto: {e}"))?;
    Ok(String::from_utf8_lossy(&s.stdout).contains("gmk87-claude"))
}

fn roda() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (arquivo, pedido) = match args.as_slice() {
        [a] => (a, None),
        [a, g, crc] if g == "--gravar" => {
            let crc = crc.trim_start_matches("0x");
            (
                a,
                Some(u32::from_str_radix(crc, 16).map_err(|_| "CRC32 inválido")?),
            )
        }
        _ => return Err("uso: gravador IMAGEM.bin [--gravar CRC32_DA_IMAGEM]".into()),
    };
    let img = std::fs::read(arquivo).map_err(|e| format!("{arquivo}: {e}"))?;
    let crc = confere_imagem(&img)?;
    println!("imagem: {:#x} bytes, CRC32 {crc:#010X}, íntegra", img.len());
    if crc == CRC_V0111 {
        return Err("este é o V0111 original: ele apaga o V0105 ao ligar, sem volta".into());
    }

    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let achados: Vec<_> = api
        .device_list()
        .filter(|d| (d.vendor_id(), d.product_id(), d.usage_page()) == (VID, PID_CABO, USAGE_PAGE))
        .collect();
    let [info] = achados[..] else {
        return Err(format!(
            "esperava um teclado no cabo, achei {}",
            achados.len()
        ));
    };
    println!("teclado: revisão USB {:04x}", info.release_number());
    if info.release_number() != REVISAO {
        return Err("só grava em teclado com o V0105".into());
    }
    if app_aberto()? {
        println!("aviso: o app GMK87 Screen está aberto; para gravar, ele precisa estar fechado");
    }
    let Some(pedido) = pedido else {
        println!("nada enviado (para gravar: --gravar {crc:08X})");
        return Ok(());
    };

    if pedido != crc {
        return Err("o CRC32 informado não é o desta imagem".into());
    }
    if app_aberto()? {
        return Err(
            "feche o app GMK87 Screen (ícone perto do relógio) e o Claude Code antes".into(),
        );
    }
    let mut cabo = Cabo(info.open_device(&api).map_err(|e| e.to_string())?);
    let atual = crc_do_teclado(&mut cabo)?;
    println!("firmware no teclado: CRC32 {atual:#010X}");
    if atual != CRC_V0105 {
        return Err("não é o V0105 conhecido; nada foi gravado".into());
    }
    println!("\nISTO PODE INUTILIZAR O TECLADO. Não tire o cabo nem desligue o computador.");
    print!("Para gravar, digite GRAVAR e Enter: ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut s = String::new();
    std::io::stdin()
        .read_line(&mut s)
        .map_err(|e| e.to_string())?;
    if s.trim() != "GRAVAR" {
        return Err("cancelado; nada foi gravado".into());
    }
    let mut ultimo = 0;
    envia_imagem(&mut cabo, &img, |i, n| {
        let pct = i * 100 / n;
        if pct != ultimo {
            ultimo = pct;
            print!("\r{pct}%  ");
            let _ = std::io::stdout().flush();
        }
    })
    .map_err(|e| format!("\n{e}\nNão desligue nem repita ainda: confira a versão primeiro."))?;
    println!("\ro teclado aceitou a imagem e vai reiniciar. Confira a versão antes de desligar.");
    Ok(())
}

fn main() {
    if let Err(e) = roda() {
        eprintln!("ERRO: {e}");
        std::process::exit(1);
    }
}
